use crate::security::{cookie_secure_flag, trust_proxy_enabled};
use axum::http::{header, HeaderMap};
use chrono::Datelike;
use lettre::{
    message::{Mailbox, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const TEMPLATE_KEYS: &[&str] = &[
    "password_reset",
    "email_verification",
    "welcome",
    "test_email",
];

pub const API_PROVIDERS: &[&str] = &[
    "resend",
    "postmark",
    "mailgun",
    "sendgrid",
    "brevo",
    "mailersend",
];

#[derive(Debug, Clone, Serialize)]
pub struct MailSettings {
    pub site_base_url: String,
    pub provider: String,
    pub from_name: String,
    pub from_email: String,
    pub reply_to: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: String,
    pub smtp_username: String,
    pub smtp_password: String,
    pub api_key: String,
    pub saved_api_providers: Vec<String>,
    pub mailgun_domain: String,
    pub mailgun_region: String,
    pub postmark_stream: String,
    pub require_email_verification: bool,
    pub send_welcome_email: bool,
}

impl MailSettings {
    pub fn is_api_provider(&self) -> bool {
        is_api_provider(&self.provider)
    }

    pub fn is_enabled(&self) -> bool {
        self.provider == "smtp" || self.is_api_provider()
    }

    pub fn has_smtp_password(&self) -> bool {
        !self.smtp_password.trim().is_empty()
    }

    pub fn has_api_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }

    pub fn saved_api_providers_csv(&self) -> String {
        self.saved_api_providers.join(",")
    }

    pub fn provider_display_name(&self) -> &'static str {
        provider_display_name(&self.provider)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct EmailTemplateRow {
    pub key: String,
    pub subject: String,
    pub html_body: String,
    pub text_body: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MailLogEntry {
    pub id: i64,
    pub template_key: String,
    pub recipient: String,
    pub provider: String,
    pub status: String,
    pub error_message: String,
    pub created_ago: String,
}

#[derive(Debug, Clone)]
pub struct TemplateVars<'a> {
    pub forum_name: &'a str,
    pub site_url: &'a str,
    pub username: &'a str,
    pub email: &'a str,
    pub action_url: &'a str,
    pub expires_minutes: u32,
}

#[derive(Debug, Clone)]
pub struct RenderedEmail {
    pub subject: String,
    pub html_body: String,
    pub text_body: String,
}

pub fn normalize_mail_provider(raw: &str) -> &'static str {
    match raw.trim() {
        "smtp" => "smtp",
        "resend" => "resend",
        "postmark" => "postmark",
        "mailgun" => "mailgun",
        "sendgrid" => "sendgrid",
        "brevo" => "brevo",
        "mailersend" => "mailersend",
        _ => "disabled",
    }
}

pub fn is_api_provider(provider: &str) -> bool {
    API_PROVIDERS.contains(&provider)
}

pub fn api_key_setting_name(provider: &str) -> Option<&'static str> {
    match provider {
        "resend" => Some("mail_api_key_resend"),
        "postmark" => Some("mail_api_key_postmark"),
        "mailgun" => Some("mail_api_key_mailgun"),
        "sendgrid" => Some("mail_api_key_sendgrid"),
        "brevo" => Some("mail_api_key_brevo"),
        "mailersend" => Some("mail_api_key_mailersend"),
        _ => None,
    }
}

pub fn provider_display_name(provider: &str) -> &'static str {
    match provider {
        "smtp" => "SMTP",
        "resend" => "Resend",
        "postmark" => "Postmark",
        "mailgun" => "Mailgun",
        "sendgrid" => "SendGrid",
        "brevo" => "Brevo",
        "mailersend" => "MailerSend",
        _ => "Disabled",
    }
}

pub fn normalize_mailgun_region(raw: &str) -> &'static str {
    match raw.trim() {
        "eu" => "eu",
        _ => "us",
    }
}

pub fn is_valid_mailgun_domain(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 253
        && trimmed.contains('.')
        && !trimmed.starts_with('.')
        && !trimmed.ends_with('.')
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

pub fn normalize_smtp_security(raw: &str) -> &'static str {
    match raw.trim() {
        "tls" => "tls",
        "none" => "none",
        _ => "starttls",
    }
}

pub fn is_valid_template_key(key: &str) -> bool {
    TEMPLATE_KEYS.contains(&key)
}

pub fn hash_token(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn resolve_public_base_url(configured: &str, headers: &HeaderMap) -> String {
    let trimmed = configured.trim().trim_end_matches('/');
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && !trimmed.chars().any(char::is_control)
    {
        return trimmed.to_string();
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| {
            !h.is_empty()
                && h.len() <= 255
                && !h
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace() || c == '/')
        })
        .unwrap_or("127.0.0.1:8080");
    let proto = if trust_proxy_enabled() {
        headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(str::trim)
            .filter(|&p| p == "https" || p == "http")
            .unwrap_or_else(|| {
                if !cookie_secure_flag().is_empty() {
                    "https"
                } else {
                    "http"
                }
            })
    } else if !cookie_secure_flag().is_empty() {
        "https"
    } else {
        "http"
    };
    format!("{proto}://{host}")
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn sanitize_header_text(input: &str) -> String {
    input
        .chars()
        .filter(|&c| c != '\r' && c != '\n' && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn html_to_plain_text(html: &str) -> String {
    let mut cleaned = String::with_capacity(html.len());
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let lower_bytes = lower.as_bytes();
    let mut i = 0;
    let mut in_tag = false;
    while i < bytes.len() {
        if !in_tag && lower[i..].starts_with("<style") {
            if let Some(end) = lower[i..].find("</style>") {
                i += end + 8;
                continue;
            }
        }
        if !in_tag && lower[i..].starts_with("<script") {
            if let Some(end) = lower[i..].find("</script>") {
                i += end + 9;
                continue;
            }
        }
        if bytes[i] == b'<' {
            if lower[i..].starts_with("<br")
                || lower[i..].starts_with("</p>")
                || lower[i..].starts_with("</div>")
                || lower[i..].starts_with("</tr>")
                || lower[i..].starts_with("</h")
                || lower[i..].starts_with("</li>")
            {
                cleaned.push('\n');
            }
            in_tag = true;
            i += 1;
            continue;
        }
        if bytes[i] == b'>' && in_tag {
            in_tag = false;
            i += 1;
            continue;
        }
        if !in_tag {
            if let Some(ch) = html[i..].chars().next() {
                cleaned.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        } else {
            let _ = lower_bytes[i];
            i += 1;
        }
    }
    let decoded = cleaned
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let mut lines = Vec::new();
    let mut prev_blank = false;
    for line in decoded.lines() {
        let trimmed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if trimmed.is_empty() {
            if !prev_blank && !lines.is_empty() {
                lines.push(String::new());
                prev_blank = true;
            }
        } else {
            lines.push(trimmed);
            prev_blank = false;
        }
    }
    lines.join("\n").trim().to_string()
}

pub fn render_template(tpl: &EmailTemplateRow, vars: &TemplateVars<'_>) -> RenderedEmail {
    let year = chrono::Utc::now().year().to_string();
    let expires = vars.expires_minutes.to_string();

    let replace_plain = |src: &str| -> String {
        src.replace("{{forum_name}}", vars.forum_name)
            .replace("{{site_url}}", vars.site_url)
            .replace("{{username}}", vars.username)
            .replace("{{email}}", vars.email)
            .replace("{{action_url}}", vars.action_url)
            .replace("{{expires_minutes}}", &expires)
            .replace("{{year}}", &year)
    };

    let replace_html = |src: &str| -> String {
        src.replace("{{forum_name}}", &escape_html(vars.forum_name))
            .replace("{{site_url}}", &escape_html(vars.site_url))
            .replace("{{username}}", &escape_html(vars.username))
            .replace("{{email}}", &escape_html(vars.email))
            .replace("{{action_url}}", &escape_html(vars.action_url))
            .replace("{{expires_minutes}}", &escape_html(&expires))
            .replace("{{year}}", &escape_html(&year))
    };

    let subject = sanitize_header_text(&replace_plain(&tpl.subject));
    let html_body = replace_html(&tpl.html_body);
    let text_body = if tpl.text_body.trim().is_empty() {
        html_to_plain_text(&html_body)
    } else {
        replace_plain(&tpl.text_body)
    };

    RenderedEmail {
        subject,
        html_body,
        text_body,
    }
}

fn wrap_default_html(heading: &str, body_inner: &str, footer_note: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>{heading}</title>
</head>
<body style="margin:0;padding:0;background-color:#e2eaf3;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#212121;">
  <table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="background-color:#e2eaf3;padding:28px 12px;">
    <tr>
      <td align="center">
        <table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="max-width:560px;background-color:#ffffff;border:1px solid #d7e2ef;border-radius:10px;overflow:hidden;">
          <tr>
            <td style="background-color:#142942;padding:20px 26px;">
              <a href="{{{{site_url}}}}" style="color:#ffffff;font-size:18px;font-weight:700;text-decoration:none;letter-spacing:-0.01em;">{{{{forum_name}}}}</a>
            </td>
          </tr>
          <tr>
            <td style="padding:26px;font-size:15px;line-height:1.6;color:#212121;">
              <h1 style="margin:0 0 14px;font-size:20px;line-height:1.3;color:#142942;">{heading}</h1>
              {body_inner}
            </td>
          </tr>
          <tr>
            <td style="background-color:#f4f9fc;border-top:1px solid #d7e2ef;padding:16px 26px;font-size:12px;line-height:1.5;color:#5d656f;">
              {footer_note}<br />
              &copy; {{{{year}}}} {{{{forum_name}}}}
            </td>
          </tr>
        </table>
      </td>
    </tr>
  </table>
</body>
</html>"#
    )
}

pub fn default_email_template(key: &str, lang: &str) -> (String, String, String) {
    let is_tr = lang == "tr";
    match (key, is_tr) {
        ("password_reset", true) => (
            "{{forum_name}} - Parola sıfırlama isteği".to_string(),
            wrap_default_html(
                "Parolanızı sıfırlayın",
                r#"<p style="margin:0 0 14px;">Merhaba <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">{{forum_name}} hesabınız için bir parola sıfırlama isteği aldık. Yeni parolanızı belirlemek için aşağıdaki butona tıklayın:</p>
<p style="margin:0 0 20px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Parolayı Sıfırla</a>
</p>
<p style="margin:0 0 10px;font-size:13px;color:#5d656f;">Bu bağlantı <strong>{{expires_minutes}} dakika</strong> boyunca ve tek kullanımlık olarak geçerlidir.</p>
<p style="margin:0;font-size:12px;color:#5d656f;word-break:break-all;">Buton çalışmıyorsa bu bağlantıyı tarayıcınıza yapıştırın:<br />{{action_url}}</p>"#,
                "Bu isteği siz yapmadıysanız bu e-postayı güvenle yok sayabilirsiniz; parolanız değişmeyecektir.",
            ),
            "Merhaba {{username}},\n\n{{forum_name}} hesabınız için parola sıfırlama bağlantınız (geçerlilik: {{expires_minutes}} dakika):\n{{action_url}}\n\nBu isteği siz yapmadıysanız bu e-postayı yok sayabilirsiniz.".to_string(),
        ),
        ("password_reset", false) => (
            "Reset your {{forum_name}} password".to_string(),
            wrap_default_html(
                "Reset your password",
                r#"<p style="margin:0 0 14px;">Hi <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">We received a request to reset the password for your {{forum_name}} account. Click the button below to choose a new password:</p>
<p style="margin:0 0 20px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Reset Password</a>
</p>
<p style="margin:0 0 10px;font-size:13px;color:#5d656f;">This single-use link expires in <strong>{{expires_minutes}} minutes</strong>.</p>
<p style="margin:0;font-size:12px;color:#5d656f;word-break:break-all;">If the button does not work, copy and paste this URL into your browser:<br />{{action_url}}</p>"#,
                "If you did not request a password reset, you can safely ignore this email and your password will remain unchanged.",
            ),
            "Hi {{username}},\n\nUse this single-use link to reset your {{forum_name}} password (expires in {{expires_minutes}} minutes):\n{{action_url}}\n\nIf you did not request this, you can safely ignore this email.".to_string(),
        ),
        ("email_verification", true) => (
            "{{forum_name}} - E-posta adresinizi doğrulayın".to_string(),
            wrap_default_html(
                "E-posta adresinizi doğrulayın",
                r#"<p style="margin:0 0 14px;">Merhaba <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">{{forum_name}} üzerindeki <strong>{{email}}</strong> adresinizi doğrulamak için aşağıdaki butona tıklayın:</p>
<p style="margin:0 0 20px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#71a437;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">E-postayı Doğrula</a>
</p>
<p style="margin:0 0 10px;font-size:13px;color:#5d656f;">Bu doğrulama bağlantısı {{expires_minutes}} dakika geçerlidir.</p>
<p style="margin:0;font-size:12px;color:#5d656f;word-break:break-all;">{{action_url}}</p>"#,
                "Bu hesap size ait değilse bu e-postayı yok sayabilirsiniz.",
            ),
            "Merhaba {{username}},\n\n{{forum_name}} e-posta adresinizi doğrulamak için bağlantı:\n{{action_url}}\n\nGeçerlilik süresi: {{expires_minutes}} dakika.".to_string(),
        ),
        ("email_verification", false) => (
            "Verify your email for {{forum_name}}".to_string(),
            wrap_default_html(
                "Verify your email address",
                r#"<p style="margin:0 0 14px;">Hi <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">Please confirm that <strong>{{email}}</strong> belongs to your {{forum_name}} account:</p>
<p style="margin:0 0 20px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#71a437;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Verify Email Address</a>
</p>
<p style="margin:0 0 10px;font-size:13px;color:#5d656f;">This link expires in {{expires_minutes}} minutes.</p>
<p style="margin:0;font-size:12px;color:#5d656f;word-break:break-all;">{{action_url}}</p>"#,
                "If you did not create an account on {{forum_name}}, you can ignore this message.",
            ),
            "Hi {{username}},\n\nVerify your email address for {{forum_name}} using this link:\n{{action_url}}\n\nExpires in {{expires_minutes}} minutes.".to_string(),
        ),
        ("welcome", true) => (
            "{{forum_name}} topluluğuna hoş geldiniz!".to_string(),
            wrap_default_html(
                "Hoş geldiniz, {{username}}!",
                r#"<p style="margin:0 0 14px;">Merhaba <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">{{forum_name}} topluluğuna katıldığınız için teşekkürler. Tartışmalara katılabilir, profilinizi düzenleyebilir ve yeni konular açabilirsiniz.</p>
<p style="margin:0 0 16px;">
  <a href="{{site_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Forumu Ziyaret Et</a>
</p>"#,
                "{{forum_name}} hesabınızla ilgili ayarlarınızı hesap panelinden yönetebilirsiniz.",
            ),
            "Merhaba {{username}},\n\n{{forum_name}} topluluğuna hoş geldiniz! Forumu ziyaret edin: {{site_url}}".to_string(),
        ),
        ("welcome", false) => (
            "Welcome to {{forum_name}}!".to_string(),
            wrap_default_html(
                "Welcome aboard, {{username}}!",
                r#"<p style="margin:0 0 14px;">Hi <strong>{{username}}</strong>,</p>
<p style="margin:0 0 18px;">Thanks for joining {{forum_name}}. You can customize your profile, bookmark helpful posts, and jump into discussions right away.</p>
<p style="margin:0 0 16px;">
  <a href="{{site_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Visit {{forum_name}}</a>
</p>"#,
                "You can manage your profile and security preferences anytime from your account settings.",
            ),
            "Hi {{username}},\n\nWelcome to {{forum_name}}! Visit the community here: {{site_url}}".to_string(),
        ),
        (_, true) => (
            "{{forum_name}} - E-posta yapılandırma testi".to_string(),
            wrap_default_html(
                "E-posta teslimatı başarılı",
                r#"<p style="margin:0 0 14px;">Merhaba <strong>{{username}}</strong>,</p>
<p style="margin:0 0 16px;">Bu mesaj, <strong>{{forum_name}}</strong> e-posta gönderim ayarlarınızın doğru çalıştığını doğrulamak için yönetim panelinden gönderildi.</p>
<p style="margin:0;font-size:13px;color:#5d656f;">Site adresi: <a href="{{site_url}}" style="color:#4d6b99;">{{site_url}}</a></p>"#,
                "NeoForum e-posta teslimat testi.",
            ),
            "Merhaba {{username}},\n\n{{forum_name}} e-posta teslimat testiniz başarıyla ulaştı. Site: {{site_url}}".to_string(),
        ),
        (_, false) => (
            "{{forum_name}} - Test Email Delivery".to_string(),
            wrap_default_html(
                "Email delivery is working",
                r#"<p style="margin:0 0 14px;">Hi <strong>{{username}}</strong>,</p>
<p style="margin:0 0 16px;">This test message confirms that your <strong>{{forum_name}}</strong> outgoing email configuration is active and delivering properly.</p>
<p style="margin:0;font-size:13px;color:#5d656f;">Forum URL: <a href="{{site_url}}" style="color:#4d6b99;">{{site_url}}</a></p>"#,
                "Sent from the NeoForum administration console.",
            ),
            "Hi {{username}},\n\nThis test email confirms that outgoing mail for {{forum_name}} is working properly. URL: {{site_url}}".to_string(),
        ),
    }
}

pub async fn send_email(
    settings: &MailSettings,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    if !settings.is_enabled() {
        return Err("Email delivery is disabled in admin settings.".into());
    }
    let from_email = settings.from_email.trim();
    let to_email = to_email.trim();
    if from_email.is_empty()
        || !from_email.contains('@')
        || from_email.chars().any(char::is_control)
    {
        return Err("Invalid 'From' email address in mail settings.".into());
    }
    if to_email.is_empty() || !to_email.contains('@') || to_email.chars().any(char::is_control) {
        return Err("Invalid recipient email address.".into());
    }
    let from_name = sanitize_header_text(if settings.from_name.trim().is_empty() {
        "NeoForum"
    } else {
        settings.from_name.trim()
    });
    let reply_to = settings.reply_to.trim();

    match settings.provider.as_str() {
        "resend" => {
            send_via_resend(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "postmark" => {
            send_via_postmark(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "mailgun" => {
            send_via_mailgun(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "sendgrid" => {
            send_via_sendgrid(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "brevo" => {
            send_via_brevo(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "mailersend" => {
            send_via_mailersend(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "smtp" => {
            send_via_smtp(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        _ => Err("Unsupported mail provider.".into()),
    }
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("NeoForum/0.1")
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn sanitize_display_name(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() && c != '<' && c != '>' && c != '"' && c != '\\')
        .collect::<String>()
        .trim()
        .to_string()
}

fn format_from_header(from_name: &str, from_email: &str) -> String {
    let clean = sanitize_display_name(from_name);
    if clean.is_empty() {
        from_email.to_string()
    } else if clean
        .chars()
        .any(|c| matches!(c, ',' | ';' | ':' | '(' | ')' | '@' | '[' | ']'))
    {
        format!("\"{clean}\" <{from_email}>")
    } else {
        format!("{clean} <{from_email}>")
    }
}

fn valid_reply_to(reply_to: &str) -> Option<&str> {
    let trimmed = reply_to.trim();
    if !trimmed.is_empty() && trimmed.contains('@') && !trimmed.chars().any(char::is_control) {
        Some(trimmed)
    } else {
        None
    }
}

fn format_api_error(provider: &str, status: reqwest::StatusCode, text: &str) -> String {
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(msg) = json
            .get("message")
            .or_else(|| json.get("Message"))
            .and_then(|m| m.as_str())
        {
            return format!("{provider} HTTP {}: {msg}", status.as_u16());
        }
        if let Some(msg) = json
            .get("errors")
            .and_then(|e| e.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("message"))
            .and_then(|m| m.as_str())
        {
            return format!("{provider} HTTP {}: {msg}", status.as_u16());
        }
    }
    let snippet: String = text.trim().chars().take(240).collect();
    if snippet.is_empty() {
        format!("{provider} HTTP {}", status.as_u16())
    } else {
        format!("{provider} HTTP {}: {snippet}", status.as_u16())
    }
}

fn percent_encode_form_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn encode_form_urlencoded(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| {
            format!(
                "{}={}",
                percent_encode_form_component(k),
                percent_encode_form_component(v)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn build_resend_payload(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> serde_json::Value {
    let mut body = serde_json::json!({
        "from": format_from_header(from_name, from_email),
        "to": [to_email],
        "subject": rendered.subject,
    });
    if !rendered.html_body.trim().is_empty() {
        body["html"] = serde_json::Value::String(rendered.html_body.clone());
    }
    if !rendered.text_body.trim().is_empty() {
        body["text"] = serde_json::Value::String(rendered.text_body.clone());
    } else if rendered.html_body.trim().is_empty() {
        body["text"] = serde_json::Value::String(rendered.subject.clone());
    }
    if let Some(rt) = valid_reply_to(reply_to) {
        body["reply_to"] = serde_json::Value::String(rt.to_string());
    }
    body
}

async fn send_via_resend(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let api_key = settings.api_key.trim();
    if api_key.is_empty() {
        return Err("Resend API key is missing.".into());
    }
    let body = build_resend_payload(from_name, from_email, reply_to, to_email, rendered);

    let client = build_http_client()?;
    let resp = client
        .post("https://api.resend.com/emails")
        .header(header::ACCEPT, "application/json")
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Resend connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("Resend", status, &text))
}

fn build_postmark_payload(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    stream: &str,
    rendered: &RenderedEmail,
) -> serde_json::Value {
    let message_stream = if stream.trim().is_empty() {
        "outbound"
    } else {
        stream.trim()
    };
    let mut body = serde_json::json!({
        "From": format_from_header(from_name, from_email),
        "To": to_email,
        "Subject": rendered.subject,
        "MessageStream": message_stream,
    });
    if !rendered.html_body.trim().is_empty() {
        body["HtmlBody"] = serde_json::Value::String(rendered.html_body.clone());
    }
    if !rendered.text_body.trim().is_empty() {
        body["TextBody"] = serde_json::Value::String(rendered.text_body.clone());
    } else if rendered.html_body.trim().is_empty() {
        body["TextBody"] = serde_json::Value::String(rendered.subject.clone());
    }
    if let Some(rt) = valid_reply_to(reply_to) {
        body["ReplyTo"] = serde_json::Value::String(rt.to_string());
    }
    body
}

async fn send_via_postmark(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let token = settings.api_key.trim();
    if token.is_empty() {
        return Err("Postmark Server Token is missing.".into());
    }
    let body = build_postmark_payload(
        from_name,
        from_email,
        reply_to,
        to_email,
        &settings.postmark_stream,
        rendered,
    );

    let client = build_http_client()?;
    let resp = client
        .post("https://api.postmarkapp.com/email")
        .header(header::ACCEPT, "application/json")
        .header("X-Postmark-Server-Token", token)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Postmark connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("Postmark", status, &text))
}

fn mailgun_messages_url(region: &str, domain: &str) -> String {
    let host = if normalize_mailgun_region(region) == "eu" {
        "api.eu.mailgun.net"
    } else {
        "api.mailgun.net"
    };
    format!("https://{host}/v3/{domain}/messages")
}

fn build_mailgun_form(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> String {
    let from_header = format_from_header(from_name, from_email);
    let mut fields: Vec<(&str, &str)> = vec![
        ("from", &from_header),
        ("to", to_email),
        ("subject", &rendered.subject),
    ];
    if !rendered.html_body.trim().is_empty() {
        fields.push(("html", &rendered.html_body));
    }
    if !rendered.text_body.trim().is_empty() {
        fields.push(("text", &rendered.text_body));
    } else if rendered.html_body.trim().is_empty() {
        fields.push(("text", &rendered.subject));
    }
    if let Some(rt) = valid_reply_to(reply_to) {
        fields.push(("h:Reply-To", rt));
    }
    encode_form_urlencoded(&fields)
}

async fn send_via_mailgun(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let api_key = settings.api_key.trim();
    if api_key.is_empty() {
        return Err("Mailgun API key is missing.".into());
    }
    let domain = settings.mailgun_domain.trim();
    if !is_valid_mailgun_domain(domain) {
        return Err("Mailgun sending domain is missing or invalid.".into());
    }

    let encoded = build_mailgun_form(from_name, from_email, reply_to, to_email, rendered);
    let url = mailgun_messages_url(&settings.mailgun_region, domain);

    let client = build_http_client()?;
    let resp = client
        .post(&url)
        .basic_auth("api", Some(api_key))
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(encoded)
        .send()
        .await
        .map_err(|e| format!("Mailgun connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("Mailgun", status, &text))
}

fn build_sendgrid_payload(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> serde_json::Value {
    let clean_name = sanitize_display_name(from_name);
    let mut from_obj = serde_json::json!({ "email": from_email });
    if !clean_name.is_empty() {
        from_obj["name"] = serde_json::Value::String(clean_name);
    }
    let mut content = Vec::new();
    if !rendered.text_body.trim().is_empty() {
        content.push(serde_json::json!({ "type": "text/plain", "value": rendered.text_body }));
    }
    if !rendered.html_body.trim().is_empty() {
        content.push(serde_json::json!({ "type": "text/html", "value": rendered.html_body }));
    }
    if content.is_empty() {
        content.push(serde_json::json!({ "type": "text/plain", "value": rendered.subject }));
    }
    let mut body = serde_json::json!({
        "personalizations": [{
            "to": [{ "email": to_email }]
        }],
        "from": from_obj,
        "subject": rendered.subject,
        "content": content,
    });
    if let Some(rt) = valid_reply_to(reply_to) {
        body["reply_to"] = serde_json::json!({ "email": rt });
    }
    body
}

async fn send_via_sendgrid(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let api_key = settings.api_key.trim();
    if api_key.is_empty() {
        return Err("SendGrid API key is missing.".into());
    }
    let body = build_sendgrid_payload(from_name, from_email, reply_to, to_email, rendered);

    let client = build_http_client()?;
    let resp = client
        .post("https://api.sendgrid.com/v3/mail/send")
        .header(header::ACCEPT, "application/json")
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("SendGrid connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("SendGrid", status, &text))
}

fn build_brevo_payload(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> serde_json::Value {
    let clean_name = sanitize_display_name(from_name);
    let mut sender_obj = serde_json::json!({ "email": from_email });
    if !clean_name.is_empty() {
        sender_obj["name"] = serde_json::Value::String(clean_name);
    }
    let mut body = serde_json::json!({
        "sender": sender_obj,
        "to": [{ "email": to_email }],
        "subject": rendered.subject,
    });
    if !rendered.html_body.trim().is_empty() {
        body["htmlContent"] = serde_json::Value::String(rendered.html_body.clone());
    }
    if !rendered.text_body.trim().is_empty() {
        body["textContent"] = serde_json::Value::String(rendered.text_body.clone());
    } else if rendered.html_body.trim().is_empty() {
        body["textContent"] = serde_json::Value::String(rendered.subject.clone());
    }
    if let Some(rt) = valid_reply_to(reply_to) {
        body["replyTo"] = serde_json::json!({ "email": rt });
    }
    body
}

async fn send_via_brevo(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let api_key = settings.api_key.trim();
    if api_key.is_empty() {
        return Err("Brevo API key is missing.".into());
    }
    let body = build_brevo_payload(from_name, from_email, reply_to, to_email, rendered);

    let client = build_http_client()?;
    let resp = client
        .post("https://api.brevo.com/v3/smtp/email")
        .header(header::ACCEPT, "application/json")
        .header("api-key", api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Brevo connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("Brevo", status, &text))
}

fn build_mailersend_payload(
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> serde_json::Value {
    let clean_name = sanitize_display_name(from_name);
    let mut from_obj = serde_json::json!({ "email": from_email });
    if !clean_name.is_empty() {
        from_obj["name"] = serde_json::Value::String(clean_name);
    }
    let mut body = serde_json::json!({
        "from": from_obj,
        "to": [{ "email": to_email }],
        "subject": rendered.subject,
    });
    if !rendered.html_body.trim().is_empty() {
        body["html"] = serde_json::Value::String(rendered.html_body.clone());
    }
    if !rendered.text_body.trim().is_empty() {
        body["text"] = serde_json::Value::String(rendered.text_body.clone());
    } else if rendered.html_body.trim().is_empty() {
        body["text"] = serde_json::Value::String(rendered.subject.clone());
    }
    if let Some(rt) = valid_reply_to(reply_to) {
        body["reply_to"] = serde_json::json!({ "email": rt });
    }
    body
}

async fn send_via_mailersend(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let api_key = settings.api_key.trim();
    if api_key.is_empty() {
        return Err("MailerSend API token is missing.".into());
    }
    let body = build_mailersend_payload(from_name, from_email, reply_to, to_email, rendered);

    let client = build_http_client()?;
    let resp = client
        .post("https://api.mailersend.com/v1/email")
        .header(header::ACCEPT, "application/json")
        .header("X-Requested-With", "XMLHttpRequest")
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("MailerSend connection failed: {e}"))?;

    if resp.status().is_success() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(format_api_error("MailerSend", status, &text))
}

async fn send_via_smtp(
    settings: &MailSettings,
    from_name: &str,
    from_email: &str,
    reply_to: &str,
    to_email: &str,
    rendered: &RenderedEmail,
) -> Result<(), String> {
    let host = settings.smtp_host.trim();
    if host.is_empty() || host.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("SMTP host is missing or invalid.".into());
    }

    let from_addr = from_email
        .parse()
        .map_err(|_| "Invalid 'From' email address format.".to_string())?;
    let to_addr = to_email
        .parse()
        .map_err(|_| "Invalid recipient email address format.".to_string())?;

    let mut builder = Message::builder()
        .from(Mailbox::new(
            (!from_name.is_empty()).then(|| from_name.to_string()),
            from_addr,
        ))
        .to(Mailbox::new(None, to_addr))
        .subject(&rendered.subject);

    if !reply_to.is_empty() {
        if let Ok(rt_addr) = reply_to.parse() {
            builder = builder.reply_to(Mailbox::new(None, rt_addr));
        }
    }

    let email = builder
        .multipart(
            MultiPart::alternative()
                .singlepart(SinglePart::plain(rendered.text_body.clone()))
                .singlepart(SinglePart::html(rendered.html_body.clone())),
        )
        .map_err(|e| format!("Failed to construct email message: {e}"))?;

    let mut transport_builder = match settings.smtp_security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host)
            .map_err(|e| format!("SMTP TLS config error: {e}"))?,
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
            .map_err(|e| format!("SMTP STARTTLS config error: {e}"))?,
    };

    transport_builder = transport_builder
        .port(settings.smtp_port)
        .timeout(Some(Duration::from_secs(15)));

    if !settings.smtp_username.trim().is_empty() {
        transport_builder = transport_builder.credentials(Credentials::new(
            settings.smtp_username.trim().to_string(),
            settings.smtp_password.clone(),
        ));
    }

    let mailer = transport_builder.build();
    mailer
        .send(email)
        .await
        .map_err(|e| format!("SMTP send failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_and_escapes_html_template_vars() {
        let tpl = EmailTemplateRow {
            key: "password_reset".into(),
            subject: "Reset for {{username}}\r\nBcc: evil@example.com".into(),
            html_body: "<p>Hello {{username}}</p><a href=\"{{action_url}}\">Go</a>".into(),
            text_body: String::new(),
            updated_at: String::new(),
        };
        let vars = TemplateVars {
            forum_name: "NeoForum",
            site_url: "https://forum.example.com",
            username: "<script>alert(1)</script>",
            email: "u@example.com",
            action_url: "https://forum.example.com/reset-password/abc?x=1&y=2",
            expires_minutes: 30,
        };
        let rendered = render_template(&tpl, &vars);
        assert!(!rendered.subject.contains('\r'));
        assert!(!rendered.subject.contains('\n'));
        assert!(rendered
            .html_body
            .contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(rendered.html_body.contains("x=1&amp;y=2"));
        assert!(rendered
            .text_body
            .contains("Hello <script>alert(1)</script>"));
    }

    #[test]
    fn hashes_tokens_deterministically_in_hex() {
        let h1 = hash_token("secret-token-123");
        let h2 = hash_token("secret-token-123");
        let h3 = hash_token("different-token");
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn strips_style_and_tags_for_plain_text_fallback() {
        let html = "<html><head><style>body{color:red;}</style></head><body><h1>Hi</h1><p>Click <b>here</b>.</p></body></html>";
        let plain = html_to_plain_text(html);
        assert!(!plain.contains("color:red"));
        assert!(plain.contains("Hi"));
        assert!(plain.contains("Click here."));
    }

    #[test]
    fn normalizes_all_supported_providers_and_mailgun_helpers() {
        for p in [
            "smtp",
            "resend",
            "postmark",
            "mailgun",
            "sendgrid",
            "brevo",
            "mailersend",
        ] {
            assert_eq!(normalize_mail_provider(p), p);
        }
        assert_eq!(normalize_mail_provider("unknown"), "disabled");
        assert!(is_api_provider("postmark"));
        assert!(is_api_provider("mailgun"));
        assert!(is_api_provider("sendgrid"));
        assert!(is_api_provider("brevo"));
        assert!(is_api_provider("mailersend"));
        assert!(!is_api_provider("smtp"));
        assert!(!is_api_provider("disabled"));

        assert!(is_valid_mailgun_domain("mg.example.com"));
        assert!(!is_valid_mailgun_domain("mg.example.com/evil"));
        assert!(!is_valid_mailgun_domain("localhost"));
        assert_eq!(
            mailgun_messages_url("eu", "mg.example.com"),
            "https://api.eu.mailgun.net/v3/mg.example.com/messages"
        );
        assert_eq!(
            mailgun_messages_url("us", "mg.example.com"),
            "https://api.mailgun.net/v3/mg.example.com/messages"
        );

        let encoded = encode_form_urlencoded(&[
            ("from", "NeoForum <no-reply@example.com>"),
            ("h:Reply-To", "help@example.com"),
        ]);
        assert!(encoded.contains("from=NeoForum+%3Cno-reply%40example.com%3E"));
        assert!(encoded.contains("h%3AReply-To=help%40example.com"));
    }

    #[test]
    fn builds_spec_compliant_payloads_for_all_six_api_providers() {
        let image_only = RenderedEmail {
            subject: "Welcome".into(),
            html_body: "<img src=\"https://example.com/logo.png\" />".into(),
            text_body: String::new(),
        };

        // Resend: omits empty text, quotes display name containing comma, strips angle brackets
        let resend = build_resend_payload(
            "Neo, <Forum>",
            "noreply@example.com",
            "help@example.com",
            "user@example.com",
            &image_only,
        );
        assert_eq!(resend["from"], "\"Neo, Forum\" <noreply@example.com>");
        assert_eq!(resend["to"][0], "user@example.com");
        assert_eq!(resend["reply_to"], "help@example.com");
        assert!(resend.get("text").is_none());
        assert!(resend.get("html").is_some());

        // Postmark: PascalCase keys, default MessageStream="outbound", omits empty TextBody
        let pm = build_postmark_payload(
            "NeoForum",
            "noreply@example.com",
            "help@example.com",
            "user@example.com",
            "",
            &image_only,
        );
        assert_eq!(pm["MessageStream"], "outbound");
        assert_eq!(pm["ReplyTo"], "help@example.com");
        assert!(pm.get("TextBody").is_none());
        assert!(pm.get("HtmlBody").is_some());

        // Mailgun: omits empty text field, includes h:Reply-To
        let mg = build_mailgun_form(
            "NeoForum",
            "noreply@example.com",
            "help@example.com",
            "user@example.com",
            &image_only,
        );
        assert!(!mg.contains("&text="));
        assert!(mg.contains("html="));
        assert!(mg.contains("h%3AReply-To=help%40example.com"));

        // SendGrid: omits empty text/plain object so API never returns 400
        let sg = build_sendgrid_payload(
            "NeoForum",
            "noreply@example.com",
            "",
            "user@example.com",
            &image_only,
        );
        assert_eq!(sg["content"].as_array().unwrap().len(), 1);
        assert_eq!(sg["content"][0]["type"], "text/html");
        assert!(sg.get("reply_to").is_none());

        // Brevo: sender/replyTo/htmlContent schema, omits empty textContent
        let br = build_brevo_payload(
            "NeoForum",
            "noreply@example.com",
            "help@example.com",
            "user@example.com",
            &image_only,
        );
        assert_eq!(br["sender"]["email"], "noreply@example.com");
        assert_eq!(br["replyTo"]["email"], "help@example.com");
        assert!(br.get("textContent").is_none());
        assert!(br.get("htmlContent").is_some());

        // MailerSend: strips forbidden < and > from from.name, omits empty text
        let ms = build_mailersend_payload(
            "Neo <Forum>",
            "noreply@example.com",
            "help@example.com",
            "user@example.com",
            &image_only,
        );
        assert_eq!(ms["from"]["name"], "Neo Forum");
        assert_eq!(ms["reply_to"]["email"], "help@example.com");
        assert!(ms.get("text").is_none());
        assert!(ms.get("html").is_some());
    }
}
