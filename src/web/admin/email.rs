use super::{
    parse_checkbox, require_admin_post, require_admin_session, resolve_error_text,
    resolve_notice_text, urlencode_param,
};
use crate::{
    db::MailSettingsUpdate,
    mail::{
        is_valid_mail_log_retention_days, is_valid_template_key, render_followed_reply_template,
        render_template, resolve_public_base_url, send_email, FollowedReplyVars, TemplateVars,
    },
    security::{client_ip, rate_limited_response},
    web::{auth::valid_email, context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::{net::SocketAddr, time::Duration};

pub(crate) async fn admin_email_page(
    State(state): State<AppState>,
    Query(query): Query<AdminEmailQuery>,
    headers: HeaderMap,
) -> Response {
    render_email_page(State(state), Query(query), headers, "provider").await
}

pub(crate) async fn admin_email_section_page(
    Path(section): Path<String>,
    State(state): State<AppState>,
    Query(query): Query<AdminEmailQuery>,
    headers: HeaderMap,
) -> Response {
    let section = match section.as_str() {
        "test" => "test",
        "templates" => "templates",
        "logs" => "logs",
        _ => "provider",
    };
    render_email_page(State(state), Query(query), headers, section).await
}

async fn render_email_page(
    State(state): State<AppState>,
    Query(query): Query<AdminEmailQuery>,
    headers: HeaderMap,
    settings_section: &str,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let mail = state.db.mail_settings();
    let detected_base_url =
        resolve_public_base_url(&mail.site_base_url, &headers, &state.base_path);
    let templates = match state.db.list_email_templates() {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_email_templates"),
    };
    let mail_logs = state.db.list_recent_mail_logs(20).unwrap_or_default();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports + m.pending_approvals)
        .unwrap_or(0);
    let admin_email = state
        .db
        .user_email_and_name(ctx.user_id)
        .ok()
        .flatten()
        .map(|(_, email, _)| email)
        .unwrap_or_default();
    let active_template_key = query
        .tab
        .as_deref()
        .filter(|k| is_valid_template_key(k))
        .unwrap_or("password_reset")
        .to_string();
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let mut error_text = resolve_error_text(&ui, query.err.as_deref());
    if let Some(detail) = query
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let short_detail: String = detail.chars().take(220).collect();
        if error_text.is_empty() {
            error_text = short_detail;
        } else {
            error_text = format!("{error_text}: {short_detail}");
        }
    }
    render_html(AdminEmailTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "email".into(),
        settings_section: settings_section.to_string(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        admin_email,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        mail,
        detected_base_url,
        templates,
        active_template_key,
        mail_logs,
    })
}

pub(crate) async fn admin_email_settings_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AdminMailSettingsForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let site_base_url = form.site_base_url.as_deref().unwrap_or("").trim();
    if !site_base_url.is_empty()
        && (!site_base_url.starts_with("https://") && !site_base_url.starts_with("http://")
            || site_base_url.len() > 250
            || site_base_url.chars().any(char::is_control))
    {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let from_email = form.from_email.as_deref().unwrap_or("").trim();
    if !from_email.is_empty() && !valid_email(from_email) {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let reply_to = form.reply_to.as_deref().unwrap_or("").trim();
    if !reply_to.is_empty() && !valid_email(reply_to) {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let mailgun_domain = form.mailgun_domain.as_deref().unwrap_or("").trim();
    if !mailgun_domain.is_empty() && !crate::mail::is_valid_mailgun_domain(mailgun_domain) {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let postmark_stream = form.postmark_stream.as_deref().unwrap_or("").trim();
    if postmark_stream.len() > 64
        || !postmark_stream
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let smtp_port = form
        .smtp_port
        .as_deref()
        .map(str::trim)
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(587);
    let update = MailSettingsUpdate {
        site_base_url,
        provider: &form.provider,
        from_name: form.from_name.as_deref().unwrap_or(""),
        from_email,
        reply_to,
        smtp_host: form.smtp_host.as_deref().unwrap_or(""),
        smtp_port,
        smtp_security: form.smtp_security.as_deref().unwrap_or("starttls"),
        smtp_username: form.smtp_username.as_deref().unwrap_or(""),
        smtp_password: form.smtp_password.as_deref().unwrap_or(""),
        clear_smtp_password: form.clear_smtp_password.as_deref() == Some("1"),
        api_key: form.api_key.as_deref().unwrap_or(""),
        clear_api_key: form.clear_api_key.as_deref() == Some("1"),
        mailgun_domain,
        mailgun_region: form.mailgun_region.as_deref().unwrap_or("us"),
        postmark_stream,
        require_email_verification: parse_checkbox(
            form.require_email_verification.as_deref(),
            form.require_email_verification_present.as_deref(),
            false,
        ),
        send_welcome_email: parse_checkbox(
            form.send_welcome_email.as_deref(),
            form.send_welcome_email_present.as_deref(),
            false,
        ),
        send_followed_reply_emails: parse_checkbox(
            form.send_followed_reply_emails.as_deref(),
            form.send_followed_reply_emails_present.as_deref(),
            false,
        ),
    };
    match state.db.update_mail_settings(ctx.user_id, &update) {
        Ok(()) => {
            Redirect::to(&state.url("/admin/settings/email/provider?notice=mail_settings_saved"))
                .into_response()
        }
        Err(err) => db_error_response(&state, err, "update_mail_settings"),
    }
}

pub(crate) async fn admin_email_test_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AdminMailTestForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "admin_mail_test", 10, Duration::from_secs(300))
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let recipient = form.recipient.trim();
    if !valid_email(recipient) {
        return Redirect::to(&state.url("/admin/settings/email/provider?err=mail_invalid"))
            .into_response();
    }
    let tpl_key = if is_valid_template_key(form.template_key.trim()) {
        form.template_key.trim()
    } else {
        "test_email"
    };
    let mail_cfg = state.db.mail_settings();
    if !mail_cfg.is_enabled() {
        return Redirect::to(&state.url("/admin/settings/email/test?err=mail_disabled"))
            .into_response();
    }
    let tpl = match state.db.get_email_template(tpl_key) {
        Ok(t) => t,
        Err(err) => return db_error_response(&state, err, "get_email_template"),
    };
    let (forum_name, _) = branded(&state);
    let base_url = resolve_public_base_url(&mail_cfg.site_base_url, &headers, &state.base_path);
    let action_url = match tpl_key {
        "password_reset" => format!("{base_url}/reset-password#example-preview-token"),
        "email_verification" => format!("{base_url}/verify-email#example-preview-token"),
        "followed_reply" => format!("{base_url}/threads/sample-discussion.1/#post-2"),
        _ => base_url.clone(),
    };
    let vars = TemplateVars {
        forum_name: &forum_name,
        site_url: &base_url,
        username: &ctx.username,
        email: recipient,
        action_url: &action_url,
        expires_minutes: if tpl_key == "email_verification" {
            1440
        } else {
            30
        },
    };
    let rendered = if tpl_key == "followed_reply" {
        let sample_unsub = format!("{base_url}/email/unsubscribe?token=example-preview-token");
        let sample_thread_unsub =
            format!("{base_url}/email/unsubscribe?token=example-preview-token&thread=1");
        render_followed_reply_template(
            &tpl,
            &vars,
            &FollowedReplyVars {
                thread_title: "Sample discussion thread",
                reply_author: &ctx.username,
                reply_snippet: "This is a preview of how followed-thread reply notifications look in your members' inbox.",
                unsubscribe_url: &sample_unsub,
                thread_unfollow_url: &sample_thread_unsub,
            },
        )
    } else {
        render_template(&tpl, &vars)
    };
    match send_email(&mail_cfg, recipient, &rendered).await {
        Ok(()) => {
            state
                .db
                .record_mail_log(tpl_key, recipient, &mail_cfg.provider, "sent", "");
            Redirect::to(&state.url(&format!(
                "/admin/settings/email/test?tab={tpl_key}&notice=mail_test_sent"
            )))
            .into_response()
        }
        Err(err) => {
            state
                .db
                .record_mail_log(tpl_key, recipient, &mail_cfg.provider, "failed", &err);
            let encoded = urlencode_param(&err.chars().take(180).collect::<String>());
            Redirect::to(&state.url(&format!(
                "/admin/settings/email/test?tab={tpl_key}&err=mail_test_failed&detail={encoded}"
            )))
            .into_response()
        }
    }
}

pub(crate) async fn admin_email_template_save_action(
    State(state): State<AppState>,
    Path(key): Path<String>,
    headers: HeaderMap,
    Form(form): Form<AdminMailTemplateForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    if !is_valid_template_key(&key) {
        return Redirect::to(
            &state.url("/admin/settings/email/templates?err=mail_template_invalid"),
        )
        .into_response();
    }
    let subject = form.subject.trim();
    let html_body = form.html_body.trim();
    let text_body = form.text_body.as_deref().unwrap_or("").trim();
    if subject.is_empty()
        || subject.len() > 200
        || html_body.is_empty()
        || html_body.len() > 180_000
        || text_body.len() > 60_000
    {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/email/templates?tab={key}&err=mail_template_invalid"
        )))
        .into_response();
    }
    match state
        .db
        .save_email_template(ctx.user_id, &key, subject, html_body, text_body)
    {
        Ok(true) => Redirect::to(&state.url(&format!(
            "/admin/settings/email/templates?tab={key}&notice=mail_template_saved"
        )))
        .into_response(),
        Ok(false) => {
            Redirect::to(&state.url("/admin/settings/email/templates?err=mail_template_invalid"))
                .into_response()
        }
        Err(err) => db_error_response(&state, err, "save_email_template"),
    }
}

pub(crate) async fn admin_email_template_reset_action(
    State(state): State<AppState>,
    Path(key): Path<String>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    if !is_valid_template_key(&key) {
        return Redirect::to(
            &state.url("/admin/settings/email/templates?err=mail_template_invalid"),
        )
        .into_response();
    }
    match state.db.reset_email_template(ctx.user_id, &key) {
        Ok(_) => Redirect::to(&state.url(&format!(
            "/admin/settings/email/templates?tab={key}&notice=mail_template_reset"
        )))
        .into_response(),
        Err(err) => db_error_response(&state, err, "reset_email_template"),
    }
}

pub(crate) async fn admin_email_log_retention_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AdminMailLogRetentionForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    if !is_valid_mail_log_retention_days(form.retention_days) {
        return Redirect::to(&state.url("/admin/settings/email/logs?err=mail_invalid"))
            .into_response();
    }
    match state
        .db
        .update_mail_log_retention(ctx.user_id, form.retention_days)
    {
        Ok(_) => {
            Redirect::to(&state.url("/admin/settings/email/logs?notice=mail_log_retention_saved"))
                .into_response()
        }
        Err(err) => db_error_response(&state, err, "update_mail_log_retention"),
    }
}

pub(crate) async fn admin_email_logs_clear_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.clear_mail_logs(ctx.user_id) {
        Ok(_) => Redirect::to(&state.url("/admin/settings/email/logs?notice=mail_logs_cleared"))
            .into_response(),
        Err(err) => db_error_response(&state, err, "clear_mail_logs"),
    }
}
