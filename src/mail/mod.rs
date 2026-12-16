mod providers;
mod templates;

pub use templates::{default_email_template, render_followed_reply_template, render_template};

use crate::security::{cookie_secure_flag, trust_proxy_enabled};
use axum::http::{header, HeaderMap};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const TEMPLATE_KEYS: &[&str] = &[
    "password_reset",
    "email_verification",
    "welcome",
    "followed_reply",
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

pub const DEFAULT_MAIL_LOG_RETENTION_DAYS: u16 = 30;

pub fn is_valid_mail_log_retention_days(days: u16) -> bool {
    matches!(days, 0 | 7 | 14 | 30 | 90)
}

pub fn normalize_mail_log_retention_days(days: u16) -> u16 {
    if is_valid_mail_log_retention_days(days) {
        days
    } else {
        DEFAULT_MAIL_LOG_RETENTION_DAYS
    }
}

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
    pub send_followed_reply_emails: bool,
    pub log_retention_days: u16,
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
pub struct FollowedReplyVars<'a> {
    pub thread_title: &'a str,
    pub reply_author: &'a str,
    pub reply_snippet: &'a str,
    pub unsubscribe_url: &'a str,
    pub thread_unfollow_url: &'a str,
}

#[derive(Debug, Clone)]
pub struct RenderedEmail {
    pub subject: String,
    pub html_body: String,
    pub text_body: String,
    pub list_unsubscribe_url: Option<String>,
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

pub fn resolve_public_base_url(configured: &str, headers: &HeaderMap, base_path: &str) -> String {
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
    format!("{proto}://{host}{base_path}")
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
    let from_name = templates::sanitize_header_text(if settings.from_name.trim().is_empty() {
        "NeoForum"
    } else {
        settings.from_name.trim()
    });
    let reply_to = settings.reply_to.trim();

    match settings.provider.as_str() {
        "resend" => {
            providers::send_via_resend(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "postmark" => {
            providers::send_via_postmark(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "mailgun" => {
            providers::send_via_mailgun(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "sendgrid" => {
            providers::send_via_sendgrid(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "brevo" => {
            providers::send_via_brevo(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "mailersend" => {
            providers::send_via_mailersend(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        "smtp" => {
            providers::send_via_smtp(
                settings, &from_name, from_email, reply_to, to_email, rendered,
            )
            .await
        }
        _ => Err("Unsupported mail provider.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_tokens_deterministically_in_hex() {
        let h1 = hash_token("secret-token-123");
        let h2 = hash_token("secret-token-123");
        let h3 = hash_token("different-token");
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }
}
