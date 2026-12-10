use super::{is_valid_mailgun_domain, normalize_mailgun_region, MailSettings, RenderedEmail};
use axum::http::header;
use lettre::{
    message::{
        header::{HeaderName, HeaderValue as LettreHeaderValue},
        Mailbox, MultiPart, SinglePart,
    },
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use std::time::Duration;

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("NeoForum/1.0.1")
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

fn rfc8058_headers(rendered: &RenderedEmail) -> Option<(String, &'static str)> {
    let url = rendered
        .list_unsubscribe_url
        .as_deref()
        .map(str::trim)
        .filter(|u| {
            (u.starts_with("https://") || u.starts_with("http://"))
                && !u.chars().any(char::is_control)
        })?;
    Some((format!("<{url}>"), "List-Unsubscribe=One-Click"))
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        body["headers"] = serde_json::json!({
            "List-Unsubscribe": unsub,
            "List-Unsubscribe-Post": post,
        });
    }
    body
}

pub(super) async fn send_via_resend(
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        body["Headers"] = serde_json::json!([
            { "Name": "List-Unsubscribe", "Value": unsub },
            { "Name": "List-Unsubscribe-Post", "Value": post },
        ]);
    }
    body
}

pub(super) async fn send_via_postmark(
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
    let rfc_headers = rfc8058_headers(rendered);
    if let Some((ref unsub, post)) = rfc_headers {
        fields.push(("h:List-Unsubscribe", unsub.as_str()));
        fields.push(("h:List-Unsubscribe-Post", post));
    }
    encode_form_urlencoded(&fields)
}

pub(super) async fn send_via_mailgun(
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        body["headers"] = serde_json::json!({
            "List-Unsubscribe": unsub,
            "List-Unsubscribe-Post": post,
        });
    }
    body
}

pub(super) async fn send_via_sendgrid(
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        body["headers"] = serde_json::json!({
            "List-Unsubscribe": unsub,
            "List-Unsubscribe-Post": post,
        });
    }
    body
}

pub(super) async fn send_via_brevo(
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        body["headers"] = serde_json::json!([
            { "name": "List-Unsubscribe", "value": unsub },
            { "name": "List-Unsubscribe-Post", "value": post },
        ]);
    }
    body
}

pub(super) async fn send_via_mailersend(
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

pub(super) async fn send_via_smtp(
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
    if let Some((unsub, post)) = rfc8058_headers(rendered) {
        builder = builder
            .raw_header(LettreHeaderValue::new(
                HeaderName::new_from_ascii_str("List-Unsubscribe"),
                unsub,
            ))
            .raw_header(LettreHeaderValue::new(
                HeaderName::new_from_ascii_str("List-Unsubscribe-Post"),
                post.to_string(),
            ));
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
    use crate::mail::{is_api_provider, normalize_mail_provider};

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
            list_unsubscribe_url: None,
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
        assert!(resend.get("headers").is_none());

        // RFC 8058 one-click headers are attached only when list_unsubscribe_url is Some
        let with_unsub = RenderedEmail {
            subject: "New reply".into(),
            html_body: "<p>Hello</p>".into(),
            text_body: "Hello".into(),
            list_unsubscribe_url: Some(
                "https://forum.example.com/email/unsubscribe?token=abc".into(),
            ),
        };
        let resend_unsub = build_resend_payload(
            "NeoForum",
            "noreply@example.com",
            "",
            "user@example.com",
            &with_unsub,
        );
        assert_eq!(
            resend_unsub["headers"]["List-Unsubscribe"],
            "<https://forum.example.com/email/unsubscribe?token=abc>"
        );
        assert_eq!(
            resend_unsub["headers"]["List-Unsubscribe-Post"],
            "List-Unsubscribe=One-Click"
        );
        let mg_unsub = build_mailgun_form(
            "NeoForum",
            "noreply@example.com",
            "",
            "user@example.com",
            &with_unsub,
        );
        assert!(mg_unsub.contains("h%3AList-Unsubscribe-Post=List-Unsubscribe%3DOne-Click"));
    }
}
