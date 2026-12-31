pub mod email;
pub mod forums;
pub mod members;
pub mod moderation;
pub mod tags;

use crate::{
    db::SessionContext,
    i18n::UiText,
    models::{
        AdminSystemInfo, AuditLogEntry, ForumExtendedSettings, SocialLinks, TurnstileSettings,
    },
    ops,
    security::{cookie_secure_flag, save_uploaded_logo, trust_proxy_enabled},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use chrono::Utc;
use std::fs;

pub(super) fn require_admin_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(String, SessionContext), Box<Response>> {
    let Some(token) = session_token(headers) else {
        let path = if state.db.has_admin().unwrap_or(false) {
            "/admin/login"
        } else {
            "/install"
        };
        return Err(Box::new(Redirect::to(&state.url(path)).into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to(&state.url("/login")).into_response()));
    };
    if !ctx.actor().can_admin() {
        return Err(Box::new(Redirect::to(&state.url("/")).into_response()));
    }
    Ok((token, ctx))
}

pub(super) fn require_admin_post(
    state: &AppState,
    headers: &HeaderMap,
    csrf_token: &str,
) -> Result<SessionContext, Box<Response>> {
    let Some(token) = session_token(headers) else {
        return Err(Box::new(Redirect::to(&state.url("/login")).into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to(&state.url("/login")).into_response()));
    };
    if !ctx.actor().can_admin() {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    if !state.db.validate_csrf(&token, csrf_token).unwrap_or(false) {
        return Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                ui_text(state).error_admin_session_expired,
            )
                .into_response(),
        ));
    }
    Ok(ctx)
}

pub(super) fn resolve_notice_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("settings_saved") => ui.admin_notice_settings_saved.clone(),
        Some("category_created") => ui.admin_notice_category_created.clone(),
        Some("category_updated") => ui.admin_notice_category_updated.clone(),
        Some("category_reordered") => ui.admin_notice_category_reordered.clone(),
        Some("category_deleted") => ui.admin_notice_category_deleted.clone(),
        Some("member_updated") => ui.admin_notice_member_updated.clone(),
        Some("spam_cleaned") => ui.admin_notice_spam_cleaned.clone(),
        Some("forum_scopes_updated") => ui.admin_notice_forum_scopes_updated.clone(),
        Some("sessions_revoked") => ui.admin_notice_sessions_revoked.clone(),
        Some("report_updated") => ui.admin_notice_report_updated.clone(),
        Some("post_approved") => ui.admin_notice_post_approved.clone(),
        Some("post_rejected") => ui.admin_notice_post_rejected.clone(),
        Some("thread_restored") => ui.admin_notice_thread_restored.clone(),
        Some("thread_purged") => ui.admin_notice_thread_purged.clone(),
        Some("post_restored") => ui.admin_notice_post_restored.clone(),
        Some("post_purged") => ui.admin_notice_post_purged.clone(),
        Some("sessions_purged") => ui.admin_notice_sessions_purged.clone(),
        Some("mail_settings_saved") => ui.admin_notice_mail_saved.clone(),
        Some("mail_test_sent") => ui.admin_notice_mail_test_sent.clone(),
        Some("mail_template_saved") => ui.admin_notice_mail_template_saved.clone(),
        Some("mail_template_reset") => ui.admin_notice_mail_template_reset.clone(),
        Some("mail_log_retention_saved") => ui.admin_notice_mail_log_retention_saved.clone(),
        Some("mail_logs_cleared") => ui.admin_notice_mail_logs_cleared.clone(),
        Some("tag_saved") => ui.admin_notice_tag_saved.clone(),
        Some("tag_deleted") => ui.admin_notice_tag_deleted.clone(),
        _ => String::new(),
    }
}

pub(super) fn resolve_error_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("category_has_threads") => ui.admin_err_category_has_threads.clone(),
        Some("category_exists") => ui.error_category_exists.clone(),
        Some("category_invalid") => ui.error_category_invalid.clone(),
        Some("node_cycle") => ui.admin_err_node_cycle.clone(),
        Some("node_has_threads_type") => ui.admin_err_node_type_threads.clone(),
        Some("invalid_link_url") => ui.admin_err_invalid_link_url.clone(),
        Some("backup_memory") => ui.admin_err_backup_unavailable.clone(),
        Some("mail_invalid") => ui.admin_err_mail_invalid.clone(),
        Some("mail_disabled") => ui.mail_err_disabled.clone(),
        Some("mail_test_failed") => ui.admin_err_mail_test_failed.clone(),
        Some("mail_template_invalid") => ui.admin_err_mail_template_invalid.clone(),
        Some("invalid_navigation") => ui.admin_navigation_invalid.clone(),
        Some("invalid_social_links") => ui.admin_social_links_invalid.clone(),
        Some("invalid_turnstile") => ui.admin_turnstile_invalid.clone(),
        Some("restore_thread_first") => ui.admin_err_restore_thread_first.clone(),
        Some("tag_invalid") => ui.error_tag_invalid.clone(),
        Some("tag_exists") => ui.error_tag_exists.clone(),
        _ => String::new(),
    }
}

pub(super) fn parse_optional_id(raw: Option<&str>) -> Option<i64> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0)
}

pub(super) fn parse_checkbox(value: Option<&str>, present: Option<&str>, default: bool) -> bool {
    if present.is_some() {
        matches!(value, Some("1") | Some("on") | Some("true"))
    } else {
        match value {
            Some("1") | Some("on") | Some("true") => true,
            Some("0") | Some("off") | Some("false") => false,
            _ => default,
        }
    }
}

pub(super) fn format_audit_rows(entries: Vec<AuditLogEntry>, ui: &UiText) -> Vec<AdminAuditRow> {
    entries
        .into_iter()
        .map(|entry| {
            let (label, tone) = match entry.action.as_str() {
                "pin_thread" => (ui.audit_act_pin_thread.clone(), "info"),
                "unpin_thread" => (ui.audit_act_unpin_thread.clone(), "info"),
                "lock_thread" => (ui.audit_act_lock_thread.clone(), "warn"),
                "unlock_thread" => (ui.audit_act_unlock_thread.clone(), "ok"),
                "set_thread_prefix" => (ui.audit_act_set_thread_prefix.clone(), "info"),
                "clear_thread_prefix" => (ui.audit_act_clear_thread_prefix.clone(), "warn"),
                "delete_thread" => (ui.audit_act_delete_thread.clone(), "danger"),
                "restore_thread" => (ui.audit_act_restore_thread.clone(), "ok"),
                "purge_thread" => (ui.audit_act_purge_thread.clone(), "danger"),
                "delete_post" => (ui.audit_act_delete_post.clone(), "danger"),
                "restore_post" => (ui.audit_act_restore_post.clone(), "ok"),
                "purge_post" => (ui.audit_act_purge_post.clone(), "danger"),
                "edit_post" => (ui.audit_act_edit_post.clone(), "info"),
                "resolve_report" => (ui.audit_act_resolve_report.clone(), "ok"),
                "dismiss_report" => (ui.audit_act_dismiss_report.clone(), "info"),
                "grant_moderator" => (ui.audit_act_grant_moderator.clone(), "ok"),
                "revoke_moderator" => (ui.audit_act_revoke_moderator.clone(), "warn"),
                "update_forum_moderator_scopes" => {
                    (ui.audit_act_update_forum_moderator_scopes.clone(), "info")
                }
                "ban_user" => (ui.audit_act_ban_user.clone(), "danger"),
                "unban_user" => (ui.audit_act_unban_user.clone(), "ok"),
                "clean_spam" => (ui.audit_act_clean_spam.clone(), "danger"),
                "approve_post" => (ui.audit_act_approve_post.clone(), "ok"),
                "reject_pending" => (ui.audit_act_reject_pending.clone(), "danger"),
                "revoke_sessions" => (ui.audit_act_revoke_sessions.clone(), "warn"),
                "update_settings" => (ui.audit_act_update_settings.clone(), "info"),
                "update_mail_settings" => (ui.audit_act_update_mail_settings.clone(), "info"),
                "update_email_template" => (ui.audit_act_update_email_template.clone(), "info"),
                "reset_email_template" => (ui.audit_act_reset_email_template.clone(), "warn"),
                "update_mail_log_retention" => {
                    (ui.audit_act_update_mail_log_retention.clone(), "info")
                }
                "clear_mail_logs" => (ui.audit_act_clear_mail_logs.clone(), "warn"),
                "create_category" => (ui.audit_act_create_category.clone(), "ok"),
                "update_category" => (ui.audit_act_update_category.clone(), "info"),
                "reorder_category" => (ui.audit_act_reorder_category.clone(), "info"),
                "delete_category" => (ui.audit_act_delete_category.clone(), "danger"),
                "purge_sessions" => (ui.audit_act_purge_sessions.clone(), "info"),
                other => (other.replace('_', " "), "info"),
            };
            AdminAuditRow {
                actor_name: entry.actor_name,
                action_label: label,
                action_tone: tone.to_string(),
                details: entry.details,
                created_ago: entry.created_ago,
            }
        })
        .collect()
}

pub(super) fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub(super) fn urlencode_param(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub(crate) async fn admin_dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let metrics = match state.db.admin_dashboard_metrics() {
        Ok(m) => m,
        Err(err) => return db_error_response(&state, err, "admin_dashboard_metrics"),
    };
    let open_reports = state.db.list_open_reports(6).unwrap_or_default();
    let recent_threads: Vec<_> = state
        .db
        .list_new_posts()
        .unwrap_or_default()
        .into_iter()
        .take(6)
        .collect();
    let audit_logs = format_audit_rows(state.db.list_recent_audit_logs(8).unwrap_or_default(), &ui);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    let has_custom_logo = !logo_url.trim().is_empty();
    let open_reports_count = metrics.open_reports + metrics.pending_approvals;
    render_html(AdminDashboardTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "dashboard".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        metrics,
        open_reports,
        recent_threads,
        audit_logs,
        cookie_secure: !cookie_secure_flag().is_empty(),
        has_custom_logo,
    })
}

fn settings_group_slug(raw: Option<&str>) -> &'static str {
    match raw {
        Some("navigation") => "navigation",
        Some("policies") => "policies",
        Some("marketing") => "marketing",
        _ => "identity",
    }
}

pub(crate) async fn admin_settings_index(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_admin_session(&state, &headers) {
        return *resp;
    }
    Redirect::to(&state.url("/admin/settings/general/identity")).into_response()
}

pub(crate) async fn admin_settings_legacy_group(
    State(state): State<AppState>,
    Path(group): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_admin_session(&state, &headers) {
        return *resp;
    }
    let group = settings_group_slug(Some(group.as_str()));
    Redirect::to(&state.url(&format!("/admin/settings/general/{group}"))).into_response()
}

pub(crate) async fn admin_settings_page(
    State(state): State<AppState>,
    Path(group): Path<String>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let settings_group = settings_group_slug(Some(group.as_str()));
    let ui = ui_text(&state);
    let settings = state.db.forum_extended_settings();
    let mut custom_nav_slots = settings.site_navigation.custom_links.clone();
    custom_nav_slots.resize_with(5, Default::default);
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports + m.pending_approvals)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    let logo_url = if settings.logo_url.is_empty() {
        String::new()
    } else {
        state.url(&settings.logo_url)
    };
    render_html(AdminSettingsTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "settings".into(),
        site_name: settings.forum_name.clone(),
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        settings,
        settings_group: settings_group.to_string(),
        custom_nav_slots,
    })
}

pub(crate) async fn admin_security_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    render_security_page(state, headers, query, "overview").await
}

pub(crate) async fn admin_security_section_page(
    Path(section): Path<String>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let section = if section == "turnstile" {
        "turnstile"
    } else {
        "overview"
    };
    render_security_page(state, headers, query, section).await
}

async fn render_security_page(
    state: AppState,
    headers: HeaderMap,
    query: AdminNoticeQuery,
    settings_section: &str,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(value) => value,
        Err(response) => return *response,
    };
    let ui = ui_text(&state);
    let settings = state.db.forum_extended_settings();
    let effective_turnstile = settings.turnstile.clone().with_env_fallback();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|metrics| metrics.open_reports + metrics.pending_approvals)
        .unwrap_or(0);
    let (site_name, logo_url) = branded(&state);
    render_html(AdminSecurityTemplate {
        ui: ui.clone(),
        base_path: state.base_path.clone(),
        section: "security".into(),
        settings_section: settings_section.to_string(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text: resolve_notice_text(&ui, query.notice.as_deref()),
        error_text: resolve_error_text(&ui, query.err.as_deref()),
        turnstile_site_key: settings.turnstile.site_key,
        turnstile_secret_saved: !settings.turnstile.secret_key.is_empty(),
        turnstile_secret_configured: !effective_turnstile.secret_key.is_empty(),
        turnstile_active: effective_turnstile.is_enabled(),
        cookie_secure: !cookie_secure_flag().is_empty(),
        trust_proxy: trust_proxy_enabled(),
        require_email_verification: state.db.mail_settings().require_email_verification,
        stopforumspam_enabled: settings.stopforumspam_enabled,
        link_approval_enabled: settings.link_approval_enabled,
    })
}

pub(crate) async fn admin_security_settings_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AdminSecuritySettingsForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(value) => value,
        Err(response) => return *response,
    };
    let mut settings = state.db.forum_extended_settings();
    let site_key = form
        .turnstile_site_key
        .as_deref()
        .unwrap_or(&settings.turnstile.site_key)
        .trim();
    let secret_key = if matches!(
        form.clear_turnstile_secret.as_deref(),
        Some("1") | Some("on") | Some("true")
    ) {
        String::new()
    } else {
        form.turnstile_secret_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&settings.turnstile.secret_key)
            .to_string()
    };
    if !TurnstileSettings::valid_key(site_key) || !TurnstileSettings::valid_key(&secret_key) {
        return Redirect::to(
            &state.url("/admin/settings/security/turnstile?err=invalid_turnstile"),
        )
        .into_response();
    }
    settings.turnstile = TurnstileSettings {
        site_key: site_key.to_string(),
        secret_key,
    };
    if form.spam_settings_present.as_deref() == Some("1") {
        settings.stopforumspam_enabled = matches!(
            form.stopforumspam_enabled.as_deref(),
            Some("1") | Some("on") | Some("true")
        );
        settings.link_approval_enabled = matches!(
            form.link_approval_enabled.as_deref(),
            Some("1") | Some("on") | Some("true")
        );
    }
    match state.db.save_extended_settings(ctx.user_id, &settings) {
        Ok(()) => {
            Redirect::to(&state.url("/admin/settings/security/turnstile?notice=settings_saved"))
                .into_response()
        }
        Err(err) => {
            tracing::error!(?err, "failed to save security settings");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_settings_save,
            )
                .into_response()
        }
    }
}

pub(crate) async fn admin_system_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    render_system_page(state, headers, query, "overview").await
}

pub(crate) async fn admin_system_section_page(
    Path(section): Path<String>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let section = match section.as_str() {
        "diagnostics" => "diagnostics",
        "ops" => "ops",
        _ => "overview",
    };
    render_system_page(state, headers, query, section).await
}

async fn render_system_page(
    state: AppState,
    headers: HeaderMap,
    query: AdminNoticeQuery,
    settings_section: &str,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let doctor = match state.db.doctor_summary() {
        Ok(d) => d,
        Err(err) => return db_error_response(&state, err, "doctor_summary"),
    };
    let metrics = match state.db.admin_dashboard_metrics() {
        Ok(m) => m,
        Err(err) => return db_error_response(&state, err, "admin_dashboard_metrics"),
    };
    let (active_sessions, expired_sessions) = state.db.count_sessions_health().unwrap_or((0, 0));
    let db_size_display = fs::metadata(&state.db_path)
        .map(|m| format_bytes(m.len()))
        .unwrap_or_else(|_| "in-memory".to_string());
    let (uploads_count, uploads_bytes) = ops::uploads_summary(&state.uploads_dir);
    let uploads_size_display = format_bytes(uploads_bytes);
    let sys = AdminSystemInfo {
        integrity: doctor.integrity,
        journal_mode: doctor.journal_mode.to_ascii_uppercase(),
        schema_version: doctor.schema_version,
        db_size_display,
        uploads_count,
        uploads_size_display,
        active_sessions,
        expired_sessions,
        cookie_secure: !cookie_secure_flag().is_empty(),
        trust_proxy: trust_proxy_enabled(),
        bind_addr: state.bind_addr.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let open_reports_count = metrics.open_reports + metrics.pending_approvals;
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminSystemTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "system".into(),
        settings_section: settings_section.to_string(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        sys,
        metrics,
    })
}

#[cfg(unix)]
fn restrict_temp_file_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_temp_file_permissions(_path: &std::path::Path) {}

pub(crate) async fn admin_download_backup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let _ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    if state.db_path == ":memory:" {
        return Redirect::to(&state.url("/admin/settings/system/ops?err=backup_memory"))
            .into_response();
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let tmp_path = std::env::temp_dir().join(format!(
        "neoforum-dl-{}-{}.db",
        stamp,
        crate::security::generate_token()
    ));
    let db_path = state.db_path.clone();
    let tmp_for_task = tmp_path.clone();
    let backup_res = tokio::task::spawn_blocking(move || {
        let tmp_str = tmp_for_task.to_string_lossy().to_string();
        ops::backup_database(&db_path, &tmp_str)?;
        restrict_temp_file_permissions(&tmp_for_task);
        Ok::<(), String>(())
    })
    .await;
    match backup_res {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            tracing::error!(%err, "admin online backup failed");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
        Err(err) => {
            tracing::error!(?err, "admin online backup task panicked");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
    }
    let bytes = match tokio::fs::read(&tmp_path).await {
        Ok(b) => b,
        Err(err) => {
            tracing::error!(?err, "failed to read generated backup snapshot");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
    };
    let _ = fs::remove_file(&tmp_path);
    let mut res = (StatusCode::OK, bytes).into_response();
    let filename = format!("attachment; filename=\"neoforum-backup-{stamp}.db\"");
    if let Ok(ct) = HeaderValue::from_str("application/vnd.sqlite3") {
        res.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cd) = HeaderValue::from_str(&filename) {
        res.headers_mut().insert(header::CONTENT_DISPOSITION, cd);
    }
    res
}

pub(crate) async fn admin_download_backup_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let _ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    if state.db_path == ":memory:" {
        return Redirect::to(&state.url("/admin/settings/system/ops?err=backup_memory"))
            .into_response();
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let tmp_path = std::env::temp_dir().join(format!(
        "neoforum-bundle-{}-{}.tar.gz",
        stamp,
        crate::security::generate_token()
    ));
    let db_path = state.db_path.clone();
    let uploads_dir = state.uploads_dir.clone();
    let tmp_for_task = tmp_path.clone();
    let backup_res = tokio::task::spawn_blocking(move || {
        let tmp_str = tmp_for_task.to_string_lossy().to_string();
        ops::backup_bundle(&db_path, &uploads_dir, &tmp_str)?;
        restrict_temp_file_permissions(&tmp_for_task);
        Ok::<(), String>(())
    })
    .await;
    match backup_res {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            tracing::error!(%err, "admin full backup bundle failed");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
        Err(err) => {
            tracing::error!(?err, "admin full backup bundle task panicked");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
    }
    let bytes = match tokio::fs::read(&tmp_path).await {
        Ok(b) => b,
        Err(err) => {
            tracing::error!(?err, "failed to read generated backup archive");
            let _ = fs::remove_file(&tmp_path);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response();
        }
    };
    let _ = fs::remove_file(&tmp_path);
    let mut res = (StatusCode::OK, bytes).into_response();
    let filename = format!("attachment; filename=\"neoforum-full-backup-{stamp}.tar.gz\"");
    if let Ok(ct) = HeaderValue::from_str("application/gzip") {
        res.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cd) = HeaderValue::from_str(&filename) {
        res.headers_mut().insert(header::CONTENT_DISPOSITION, cd);
    }
    res
}

pub(crate) async fn admin_purge_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.purge_expired_sessions(ctx.user_id) {
        Ok(_) => Redirect::to(&state.url("/admin/system?notice=sessions_purged")).into_response(),
        Err(err) => db_error_response(&state, err, "purge_expired_sessions"),
    }
}

pub(crate) async fn admin_settings_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AdminSettingsForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let group = settings_group_slug(form.group.as_deref());
    let name = form.forum_name.trim();
    let uploaded_logo = form
        .logo_upload_data
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_logo = if let Some(data_url) = uploaded_logo {
        match save_uploaded_logo(&state.uploads_dir, data_url) {
            Ok(path) => path,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    ui_text(&state).logo_upload_too_large,
                )
                    .into_response();
            }
        }
    } else {
        form.forum_logo_url.trim().to_string()
    };
    let logo = resolved_logo.as_str();
    let safe_logo = logo.is_empty() || logo.starts_with("/static/") || logo.starts_with("https://");
    if name.is_empty() || name.len() > 60 || !safe_logo || logo.chars().any(char::is_control) {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_forum_settings_invalid,
        )
            .into_response();
    }
    if form.language != "en" && form.language != "tr" {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_language_unsupported,
        )
            .into_response();
    }
    let existing = state.db.forum_extended_settings();
    let update_social_url = |submitted: Option<&str>, current: &str| match submitted {
        Some(value) => SocialLinks::validated_url(value),
        None => Some(current.to_string()),
    };
    let Some(social_website) = update_social_url(
        form.social_website_url.as_deref(),
        &existing.social_links.website,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_x) = update_social_url(form.social_x_url.as_deref(), &existing.social_links.x)
    else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_facebook) = update_social_url(
        form.social_facebook_url.as_deref(),
        &existing.social_links.facebook,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_linkedin) = update_social_url(
        form.social_linkedin_url.as_deref(),
        &existing.social_links.linkedin,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_youtube) = update_social_url(
        form.social_youtube_url.as_deref(),
        &existing.social_links.youtube,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_github) = update_social_url(
        form.social_github_url.as_deref(),
        &existing.social_links.github,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let Some(social_discord) = update_social_url(
        form.social_discord_url.as_deref(),
        &existing.social_links.discord,
    ) else {
        return Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?err=invalid_social_links"
        )))
        .into_response();
    };
    let social_links = SocialLinks {
        website: social_website,
        x: social_x,
        facebook: social_facebook,
        linkedin: social_linkedin,
        youtube: social_youtube,
        github: social_github,
        discord: social_discord,
    };
    let tagline = form
        .tagline
        .as_deref()
        .map(|s| s.trim().chars().take(160).collect::<String>())
        .unwrap_or(existing.tagline);
    let homepage_title = form
        .homepage_title
        .as_deref()
        .map(|s| {
            s.trim()
                .chars()
                .filter(|character| !character.is_control())
                .take(100)
                .collect::<String>()
        })
        .unwrap_or(existing.homepage_title);
    let homepage_content = match form.homepage_content.as_deref() {
        Some("latest") => "latest".to_string(),
        Some("forums") => "forums".to_string(),
        _ => existing.homepage_content,
    };
    let registration_open = match form.registration_open.as_deref() {
        Some("1") | Some("on") | Some("true") => true,
        Some("0") | Some("off") | Some("false") => false,
        _ => existing.registration_open,
    };
    let announcement_text = form
        .announcement_text
        .as_deref()
        .map(|s| s.trim().chars().take(280).collect::<String>())
        .unwrap_or(existing.announcement_text);
    let announcement_style = match form.announcement_style.as_deref() {
        Some("warning") => "warning".to_string(),
        Some("info") => "info".to_string(),
        _ => existing.announcement_style,
    };
    let new_account_cooldown_mins = form
        .new_account_cooldown_mins
        .unwrap_or(existing.new_account_cooldown_mins)
        .clamp(0, 1440);
    let analytics_ga_id = match form.analytics_ga_id.as_deref() {
        Some(raw) => crate::security::normalize_ga_measurement_id(raw),
        None => existing.analytics_ga_id,
    };
    let upload_max_kb = form
        .upload_max_kb
        .unwrap_or(existing.upload_max_kb)
        .clamp(64, 20480);
    let upload_webp_enabled = parse_checkbox(
        form.upload_webp_enabled.as_deref(),
        form.upload_webp_enabled_present.as_deref(),
        existing.upload_webp_enabled,
    );
    let upload_max_dimension = form
        .upload_max_dimension
        .unwrap_or(existing.upload_max_dimension)
        .clamp(0, 8192);

    let mut navigation = existing.navigation.clone();
    navigation.trending = parse_checkbox(
        form.nav_show_trending.as_deref(),
        form.nav_show_trending_present.as_deref(),
        navigation.trending,
    );
    navigation.forums = parse_checkbox(
        form.nav_show_forums.as_deref(),
        form.nav_show_forums_present.as_deref(),
        navigation.forums,
    );
    navigation.latest = parse_checkbox(
        form.nav_show_latest.as_deref(),
        form.nav_show_latest_present.as_deref(),
        navigation.latest,
    );
    navigation.unanswered = parse_checkbox(
        form.nav_show_unanswered.as_deref(),
        form.nav_show_unanswered_present.as_deref(),
        navigation.unanswered,
    );
    navigation.top = parse_checkbox(
        form.nav_show_top.as_deref(),
        form.nav_show_top_present.as_deref(),
        navigation.top,
    );
    navigation.guides = parse_checkbox(
        form.nav_show_guides.as_deref(),
        form.nav_show_guides_present.as_deref(),
        navigation.guides,
    );
    let mut site_navigation = existing.site_navigation.clone();
    let mut site_navigation_custom_links_configured =
        existing.site_navigation_custom_links_configured;
    site_navigation.home = parse_checkbox(
        form.site_nav_show_home.as_deref(),
        form.site_nav_show_home_present.as_deref(),
        site_navigation.home,
    );
    site_navigation.top = parse_checkbox(
        form.site_nav_show_top.as_deref(),
        form.site_nav_show_top_present.as_deref(),
        site_navigation.top,
    );
    site_navigation.guides = parse_checkbox(
        form.site_nav_show_guides.as_deref(),
        form.site_nav_show_guides_present.as_deref(),
        site_navigation.guides,
    );
    if form.custom_nav_links_present.is_some() {
        let submitted_links = [
            (
                form.custom_nav_label_0.as_deref().unwrap_or(""),
                form.custom_nav_url_0.as_deref().unwrap_or(""),
                form.custom_nav_new_tab_0.as_deref(),
            ),
            (
                form.custom_nav_label_1.as_deref().unwrap_or(""),
                form.custom_nav_url_1.as_deref().unwrap_or(""),
                form.custom_nav_new_tab_1.as_deref(),
            ),
            (
                form.custom_nav_label_2.as_deref().unwrap_or(""),
                form.custom_nav_url_2.as_deref().unwrap_or(""),
                form.custom_nav_new_tab_2.as_deref(),
            ),
            (
                form.custom_nav_label_3.as_deref().unwrap_or(""),
                form.custom_nav_url_3.as_deref().unwrap_or(""),
                form.custom_nav_new_tab_3.as_deref(),
            ),
            (
                form.custom_nav_label_4.as_deref().unwrap_or(""),
                form.custom_nav_url_4.as_deref().unwrap_or(""),
                form.custom_nav_new_tab_4.as_deref(),
            ),
        ];
        let mut custom_links = Vec::new();
        for (label, url, new_tab) in submitted_links {
            if label.trim().is_empty() && url.trim().is_empty() {
                continue;
            }
            let Some(link) = crate::models::CustomNavigationLink::validated(
                label,
                url,
                matches!(new_tab, Some("1") | Some("on") | Some("true")),
            ) else {
                return Redirect::to(&state.url(&format!(
                    "/admin/settings/general/{group}?err=invalid_navigation"
                )))
                .into_response();
            };
            custom_links.push(link);
        }
        if custom_links != site_navigation.custom_links {
            site_navigation_custom_links_configured = true;
        }
        site_navigation.custom_links = custom_links;
    }

    let updated = ForumExtendedSettings {
        forum_name: name.to_string(),
        logo_url: resolved_logo,
        tagline,
        homepage_title,
        homepage_content,
        language: form.language,
        registration_open,
        announcement_text,
        announcement_style,
        new_account_cooldown_mins,
        analytics_ga_id,
        navigation,
        site_navigation,
        site_navigation_custom_links_configured,
        social_links,
        turnstile: existing.turnstile,
        stopforumspam_enabled: existing.stopforumspam_enabled,
        link_approval_enabled: existing.link_approval_enabled,
        upload_max_kb,
        upload_webp_enabled,
        upload_max_dimension,
    };
    match state.db.save_extended_settings(ctx.user_id, &updated) {
        Ok(()) => Redirect::to(&state.url(&format!(
            "/admin/settings/general/{group}?notice=settings_saved"
        )))
        .into_response(),
        Err(err) => {
            tracing::error!(?err, "failed to save forum settings");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_settings_save,
            )
                .into_response()
        }
    }
}
