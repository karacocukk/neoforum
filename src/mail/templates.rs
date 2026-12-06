use super::{EmailTemplateRow, FollowedReplyVars, RenderedEmail, TemplateVars};
use chrono::Datelike;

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

pub(super) fn sanitize_header_text(input: &str) -> String {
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
        list_unsubscribe_url: None,
    }
}

pub fn render_followed_reply_template(
    tpl: &EmailTemplateRow,
    vars: &TemplateVars<'_>,
    reply: &FollowedReplyVars<'_>,
) -> RenderedEmail {
    let base = render_template(tpl, vars);
    let subject = sanitize_header_text(
        &base
            .subject
            .replace("{{thread_title}}", reply.thread_title)
            .replace("{{reply_author}}", reply.reply_author)
            .replace("{{reply_snippet}}", reply.reply_snippet),
    );
    let html_body = base
        .html_body
        .replace("{{thread_title}}", &escape_html(reply.thread_title))
        .replace("{{reply_author}}", &escape_html(reply.reply_author))
        .replace("{{reply_snippet}}", &escape_html(reply.reply_snippet))
        .replace("{{unsubscribe_url}}", &escape_html(reply.unsubscribe_url))
        .replace(
            "{{thread_unfollow_url}}",
            &escape_html(reply.thread_unfollow_url),
        );
    let text_body = base
        .text_body
        .replace("{{thread_title}}", reply.thread_title)
        .replace("{{reply_author}}", reply.reply_author)
        .replace("{{reply_snippet}}", reply.reply_snippet)
        .replace("{{unsubscribe_url}}", reply.unsubscribe_url)
        .replace("{{thread_unfollow_url}}", reply.thread_unfollow_url);
    let list_unsubscribe_url = (!reply.unsubscribe_url.trim().is_empty())
        .then(|| sanitize_header_text(reply.unsubscribe_url));
    RenderedEmail {
        subject,
        html_body,
        text_body,
        list_unsubscribe_url,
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
        ("followed_reply", true) => (
            "{{thread_title}} konusuna yeni yanıt - {{forum_name}}".to_string(),
            wrap_default_html(
                "Takip ettiğiniz konuya yeni yanıt",
                r#"<p style="margin:0 0 14px;">Merhaba <strong>{{username}}</strong>,</p>
<p style="margin:0 0 12px;"><strong>{{reply_author}}</strong>, takip ettiğiniz <strong>{{thread_title}}</strong> konusuna yeni bir yanıt yazdı:</p>
<div style="margin:0 0 18px;padding:12px 14px;background-color:#f4f9fc;border-left:3px solid #4d6b99;border-radius:4px;font-size:13px;color:#212121;">{{reply_snippet}}</div>
<p style="margin:0 0 18px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">Yanıtı Görüntüle</a>
</p>
<p style="margin:0;font-size:12px;color:#5d656f;">Konuyu tekrar ziyaret edene kadar bu konu için başka e-posta gönderilmez.</p>"#,
                "<a href=\"{{thread_unfollow_url}}\" style=\"color:#4d6b99;\">Bu konuyu takipten çık</a> &middot; <a href=\"{{unsubscribe_url}}\" style=\"color:#4d6b99;\">E-posta bildirimlerini kapat</a>",
            ),
            "Merhaba {{username}},\n\n{{reply_author}}, takip ettiğiniz \"{{thread_title}}\" konusuna yanıt yazdı:\n\n\"{{reply_snippet}}\"\n\nYanıtı görüntüle: {{action_url}}\n\nKonuyu tekrar ziyaret edene kadar bu konu için başka e-posta gönderilmez.\nBu konuyu takipten çık: {{thread_unfollow_url}}\nTüm konu e-postalarını kapat: {{unsubscribe_url}}".to_string(),
        ),
        ("followed_reply", false) => (
            "New reply in {{thread_title}} - {{forum_name}}".to_string(),
            wrap_default_html(
                "New reply in a followed thread",
                r#"<p style="margin:0 0 14px;">Hi <strong>{{username}}</strong>,</p>
<p style="margin:0 0 12px;"><strong>{{reply_author}}</strong> replied to <strong>{{thread_title}}</strong>:</p>
<div style="margin:0 0 18px;padding:12px 14px;background-color:#f4f9fc;border-left:3px solid #4d6b99;border-radius:4px;font-size:13px;color:#212121;">{{reply_snippet}}</div>
<p style="margin:0 0 18px;">
  <a href="{{action_url}}" style="display:inline-block;background-color:#4d6b99;color:#ffffff;font-weight:600;font-size:14px;text-decoration:none;padding:11px 22px;border-radius:6px;">View Reply</a>
</p>
<p style="margin:0;font-size:12px;color:#5d656f;">You will not receive another email for this thread until you visit it again.</p>"#,
                "<a href=\"{{thread_unfollow_url}}\" style=\"color:#4d6b99;\">Unfollow this thread</a> &middot; <a href=\"{{unsubscribe_url}}\" style=\"color:#4d6b99;\">Unsubscribe from reply emails</a>",
            ),
            "Hi {{username}},\n\n{{reply_author}} replied to \"{{thread_title}}\":\n\n\"{{reply_snippet}}\"\n\nView reply: {{action_url}}\n\nYou will not receive another email for this thread until you visit it again.\nUnfollow this thread: {{thread_unfollow_url}}\nUnsubscribe from reply emails: {{unsubscribe_url}}".to_string(),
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
    fn strips_style_and_tags_for_plain_text_fallback() {
        let html = "<html><head><style>body{color:red;}</style></head><body><h1>Hi</h1><p>Click <b>here</b>.</p></body></html>";
        let plain = html_to_plain_text(html);
        assert!(!plain.contains("color:red"));
        assert!(plain.contains("Hi"));
        assert!(plain.contains("Click here."));
    }
}
