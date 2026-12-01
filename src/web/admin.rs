use crate::{
    db::{NodeInput, SessionContext},
    i18n::UiText,
    models::{AdminSystemInfo, AuditLogEntry, ForumExtendedSettings, Pagination},
    ops,
    security::{
        attach_pre_auth_csrf_cookie, clear_pre_auth_csrf_cookie, client_ip, cookie_secure_flag,
        pre_auth_csrf_token, rate_limited_response, save_uploaded_logo, trust_proxy_enabled,
        verify_pre_auth_csrf,
    },
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use chrono::Utc;
use std::{fs, net::SocketAddr, time::Duration};

const AUTH_RATE_LIMIT: usize = 10;
const AUTH_RATE_WINDOW: Duration = Duration::from_secs(300);
const ADMIN_MEMBERS_PER_PAGE: usize = 25;
const ADMIN_LOGS_PER_PAGE: usize = 25;

fn require_admin_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(String, SessionContext), Box<Response>> {
    let Some(token) = session_token(headers) else {
        let path = if state.db.has_admin().unwrap_or(false) {
            "/admin/login"
        } else {
            "/install"
        };
        return Err(Box::new(Redirect::to(path).into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to("/login").into_response()));
    };
    if !ctx.actor().can_admin() {
        return Err(Box::new(Redirect::to("/").into_response()));
    }
    Ok((token, ctx))
}

fn require_admin_post(
    state: &AppState,
    headers: &HeaderMap,
    csrf_token: &str,
) -> Result<SessionContext, Box<Response>> {
    let Some(token) = session_token(headers) else {
        return Err(Box::new(Redirect::to("/login").into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to("/login").into_response()));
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

fn resolve_notice_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("settings_saved") => ui.admin_notice_settings_saved.clone(),
        Some("category_created") => ui.admin_notice_category_created.clone(),
        Some("category_updated") => ui.admin_notice_category_updated.clone(),
        Some("category_reordered") => ui.admin_notice_category_reordered.clone(),
        Some("category_deleted") => ui.admin_notice_category_deleted.clone(),
        Some("member_updated") => ui.admin_notice_member_updated.clone(),
        Some("sessions_revoked") => ui.admin_notice_sessions_revoked.clone(),
        Some("report_updated") => ui.admin_notice_report_updated.clone(),
        Some("sessions_purged") => ui.admin_notice_sessions_purged.clone(),
        _ => String::new(),
    }
}

fn resolve_error_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("category_has_threads") => ui.admin_err_category_has_threads.clone(),
        Some("category_exists") => ui.error_category_exists.clone(),
        Some("category_invalid") => ui.error_category_invalid.clone(),
        Some("node_cycle") => ui.admin_err_node_cycle.clone(),
        Some("node_has_threads_type") => ui.admin_err_node_type_threads.clone(),
        Some("invalid_link_url") => ui.admin_err_invalid_link_url.clone(),
        Some("backup_memory") => ui.admin_err_backup_unavailable.clone(),
        _ => String::new(),
    }
}

fn parse_optional_id(raw: Option<&str>) -> Option<i64> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0)
}

fn parse_checkbox(value: Option<&str>, present: Option<&str>, default: bool) -> bool {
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

fn valid_node_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 500
        && !trimmed.chars().any(char::is_control)
        && (trimmed.starts_with("https://")
            || trimmed.starts_with("http://")
            || trimmed.starts_with('/'))
}

fn format_audit_rows(entries: Vec<AuditLogEntry>, ui: &UiText) -> Vec<AdminAuditRow> {
    entries
        .into_iter()
        .map(|entry| {
            let (label, tone) = match entry.action.as_str() {
                "pin_thread" => (ui.audit_act_pin_thread.clone(), "info"),
                "unpin_thread" => (ui.audit_act_unpin_thread.clone(), "info"),
                "lock_thread" => (ui.audit_act_lock_thread.clone(), "warn"),
                "unlock_thread" => (ui.audit_act_unlock_thread.clone(), "ok"),
                "delete_thread" => (ui.audit_act_delete_thread.clone(), "danger"),
                "delete_post" => (ui.audit_act_delete_post.clone(), "danger"),
                "edit_post" => (ui.audit_act_edit_post.clone(), "info"),
                "resolve_report" => (ui.audit_act_resolve_report.clone(), "ok"),
                "dismiss_report" => (ui.audit_act_dismiss_report.clone(), "info"),
                "grant_moderator" => (ui.audit_act_grant_moderator.clone(), "ok"),
                "revoke_moderator" => (ui.audit_act_revoke_moderator.clone(), "warn"),
                "ban_user" => (ui.audit_act_ban_user.clone(), "danger"),
                "unban_user" => (ui.audit_act_unban_user.clone(), "ok"),
                "revoke_sessions" => (ui.audit_act_revoke_sessions.clone(), "warn"),
                "update_settings" => (ui.audit_act_update_settings.clone(), "info"),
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

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn urlencode_param(value: &str) -> String {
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
    let open_reports_count = metrics.open_reports;
    render_html(AdminDashboardTemplate {
        ui,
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

pub(crate) async fn admin_settings_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let settings = state.db.forum_extended_settings();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminSettingsTemplate {
        ui,
        section: "settings".into(),
        site_name: settings.forum_name.clone(),
        logo_url: settings.logo_url.clone(),
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        settings,
    })
}

pub(crate) async fn admin_forums_page(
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
    let categories = state.db.list_categories().unwrap_or_default();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminForumsTemplate {
        ui,
        section: "forums".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        categories,
    })
}

pub(crate) async fn admin_members_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminMembersQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let search = query.q.as_deref().unwrap_or("").trim().to_string();
    let filter = match query.filter.as_deref() {
        Some("staff") => "staff",
        Some("moderators") => "moderators",
        Some("banned") => "banned",
        _ => "all",
    }
    .to_string();
    let (_, total_count) = match state.db.list_members_filtered(&search, &filter, 0, 1) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_members_count"),
    };
    let mut extras = Vec::new();
    if !search.is_empty() {
        extras.push(format!("q={}", urlencode_param(&search)));
    }
    if filter != "all" {
        extras.push(format!("filter={filter}"));
    }
    let pagination = Pagination::build(
        query.page,
        total_count,
        ADMIN_MEMBERS_PER_PAGE,
        "/admin/members",
        extras.join("&"),
    );
    let (members, _) = match state.db.list_members_filtered(
        &search,
        &filter,
        pagination.offset(ADMIN_MEMBERS_PER_PAGE),
        ADMIN_MEMBERS_PER_PAGE,
    ) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_members_filtered"),
    };
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminMembersTemplate {
        ui,
        section: "members".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        members,
        query: search,
        filter,
        pagination,
    })
}

pub(crate) async fn admin_moderation_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminModerationQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let report_status = match query.report_status.as_deref() {
        Some("resolved") => "resolved",
        Some("dismissed") => "dismissed",
        Some("all") => "all",
        _ => "open",
    }
    .to_string();
    let log_filter = match query.log_filter.as_deref() {
        Some("moderation") => "moderation",
        Some("members") => "members",
        Some("settings") => "settings",
        _ => "all",
    }
    .to_string();

    let reports = state
        .db
        .list_reports_filtered(&report_status, 40)
        .unwrap_or_default();
    let (_, total_logs) = state
        .db
        .list_audit_logs_filtered(&log_filter, 0, 1)
        .unwrap_or((Vec::new(), 0));
    let mut extras = Vec::new();
    if report_status != "open" {
        extras.push(format!("report_status={report_status}"));
    }
    if log_filter != "all" {
        extras.push(format!("log_filter={log_filter}"));
    }
    let pagination = Pagination::build(
        query.page,
        total_logs,
        ADMIN_LOGS_PER_PAGE,
        "/admin/moderation",
        extras.join("&"),
    );
    let (raw_logs, _) = state
        .db
        .list_audit_logs_filtered(
            &log_filter,
            pagination.offset(ADMIN_LOGS_PER_PAGE),
            ADMIN_LOGS_PER_PAGE,
        )
        .unwrap_or((Vec::new(), 0));
    let audit_logs = format_audit_rows(raw_logs, &ui);
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminModerationTemplate {
        ui,
        section: "moderation".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        reports,
        report_status,
        audit_logs,
        log_filter,
        pagination,
    })
}

pub(crate) async fn admin_system_page(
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
    let sys = AdminSystemInfo {
        integrity: doctor.integrity,
        journal_mode: doctor.journal_mode.to_ascii_uppercase(),
        schema_version: doctor.schema_version,
        db_size_display,
        active_sessions,
        expired_sessions,
        cookie_secure: !cookie_secure_flag().is_empty(),
        trust_proxy: trust_proxy_enabled(),
        bind_addr: state.bind_addr.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let open_reports_count = metrics.open_reports;
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminSystemTemplate {
        ui,
        section: "system".into(),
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
        return Redirect::to("/admin/system?err=backup_memory").into_response();
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let tmp_path = std::env::temp_dir().join(format!(
        "neoforum-dl-{}-{}.db",
        stamp,
        Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let tmp_str = tmp_path.to_string_lossy().to_string();
    if let Err(err) = ops::backup_database(&state.db_path, &tmp_str) {
        tracing::error!(%err, "admin online backup failed");
        let _ = fs::remove_file(&tmp_path);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            ui_text(&state).error_internal,
        )
            .into_response();
    }
    let bytes = match fs::read(&tmp_path) {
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
        Ok(_) => Redirect::to("/admin/system?notice=sessions_purged").into_response(),
        Err(err) => db_error_response(&state, err, "purge_expired_sessions"),
    }
}

pub(crate) fn detect_browser_language(headers: &HeaderMap) -> &'static str {
    let Some(raw) = headers
        .get(axum::http::header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
    else {
        return "en";
    };
    for part in raw.split(',') {
        let tag = part
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if tag == "tr" || tag.starts_with("tr-") {
            return "tr";
        }
        if tag == "en" || tag.starts_with("en-") {
            return "en";
        }
    }
    "en"
}

pub(crate) async fn install_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<InstallQuery>,
) -> Response {
    if state.db.has_admin().unwrap_or(false) {
        return Redirect::to("/login").into_response();
    }
    let Some(language) = query.lang.filter(|lang| lang == "tr" || lang == "en") else {
        let detected = detect_browser_language(&headers);
        return Redirect::to(&format!("/install?lang={detected}")).into_response();
    };
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(InstallerTemplate {
        ui: UiText::new(&language),
        language,
        csrf_token: csrf_token.clone(),
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token)
}

pub(crate) async fn install_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AdminSetupForm>,
) -> Response {
    let install_ui = UiText::new(&form.language);
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "auth", AUTH_RATE_LIMIT, AUTH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, install_ui.error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, install_ui.error_csrf_invalid).into_response();
    }
    let username = form.username.trim();
    let email = form.email.trim();
    let forum_name = form.forum_name.trim();
    let uploaded_logo = form
        .logo_upload_data
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_logo = if let Some(data_url) = uploaded_logo {
        match save_uploaded_logo(data_url) {
            Ok(path) => path,
            Err(_) => {
                return (StatusCode::BAD_REQUEST, install_ui.logo_upload_too_large).into_response();
            }
        }
    } else {
        form.forum_logo_url.trim().to_string()
    };
    let logo_url = resolved_logo.as_str();
    if form.language != "en" && form.language != "tr" {
        return (
            StatusCode::BAD_REQUEST,
            install_ui.error_language_unsupported,
        )
            .into_response();
    }
    if username.len() < 3
        || username.len() > 32
        || !username
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return (StatusCode::BAD_REQUEST, install_ui.error_username_invalid).into_response();
    }
    if !valid_email(email) {
        return (StatusCode::BAD_REQUEST, install_ui.error_email_invalid).into_response();
    }
    if form.password.len() < 12
        || form.password.len() > 128
        || form.password != form.password_confirm
    {
        return (StatusCode::BAD_REQUEST, install_ui.error_password_invalid).into_response();
    }
    if forum_name.len() < 2
        || forum_name.len() > 60
        || logo_url.len() > 500
        || !(logo_url.is_empty()
            || logo_url.starts_with("/static/")
            || logo_url.starts_with("https://"))
        || logo_url.chars().any(char::is_control)
    {
        return (
            StatusCode::BAD_REQUEST,
            install_ui.error_forum_identity_invalid,
        )
            .into_response();
    }
    match state.db.create_first_admin(username, email, &form.password) {
        Ok(true) => match state
            .db
            .save_forum_settings(forum_name, logo_url)
            .and_then(|_| state.db.save_forum_language(&form.language))
            .and_then(|_| state.db.login_user(username, &form.password))
        {
            Ok(Some(token)) => {
                let res = clear_pre_auth_csrf_cookie(Redirect::to("/admin").into_response());
                session_cookie_response(res, &token)
            }
            _ => clear_pre_auth_csrf_cookie(Redirect::to("/admin/login").into_response()),
        },
        Ok(false) => clear_pre_auth_csrf_cookie(Redirect::to("/admin/login").into_response()),
        Err(err) => {
            tracing::error!(?err, "failed to create initial administrator");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                install_ui.error_admin_create,
            )
                .into_response()
        }
    }
}

pub(crate) async fn admin_create_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NewCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let name = form.name.trim();
    let description = form.description.trim();
    let node_type = match form.node_type.as_deref() {
        Some("category") => "category",
        Some("link") => "link",
        _ => "forum",
    };
    let slug_src = form
        .custom_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    if name.is_empty()
        || name.len() > 80
        || description.len() > 300
        || crate::markdown::slugify(slug_src).is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_category_invalid,
        )
            .into_response();
    }
    let link_url = form.link_url.as_deref().unwrap_or("").trim();
    if node_type == "link" && !valid_node_link_url(link_url) {
        return Redirect::to("/admin/forums?err=invalid_link_url").into_response();
    }
    let sort_order = form
        .sort_order
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|v| v.clamp(0, 9999));
    let input = NodeInput {
        node_type,
        parent_id: parse_optional_id(form.parent_id.as_deref()),
        name,
        custom_slug: form.custom_slug.as_deref(),
        description,
        sort_order,
        display_in_list: parse_checkbox(
            form.display_in_list.as_deref(),
            form.display_in_list_present.as_deref(),
            true,
        ),
        allow_posting: parse_checkbox(
            form.allow_posting.as_deref(),
            form.allow_posting_present.as_deref(),
            true,
        ),
        link_url,
    };
    match state.db.create_node(ctx.user_id, &input) {
        Ok(_) => Redirect::to("/admin/forums?notice=category_created").into_response(),
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            (StatusCode::CONFLICT, ui_text(&state).error_category_exists).into_response()
        }
        Err(err) => {
            tracing::error!(?err, "failed to create node");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_category_create,
            )
                .into_response()
        }
    }
}

pub(crate) async fn admin_update_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<EditCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let name = form.name.trim();
    let description = form.description.trim();
    let node_type = match form.node_type.as_deref() {
        Some("category") => "category",
        Some("link") => "link",
        _ => "forum",
    };
    let slug_src = form
        .custom_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    if name.is_empty()
        || name.len() > 80
        || description.len() > 300
        || crate::markdown::slugify(slug_src).is_empty()
    {
        return Redirect::to("/admin/forums?err=category_invalid").into_response();
    }
    let link_url = form.link_url.as_deref().unwrap_or("").trim();
    if node_type == "link" && !valid_node_link_url(link_url) {
        return Redirect::to("/admin/forums?err=invalid_link_url").into_response();
    }
    let sort_order = form
        .sort_order
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|v| v.clamp(0, 9999));
    let input = NodeInput {
        node_type,
        parent_id: parse_optional_id(form.parent_id.as_deref()),
        name,
        custom_slug: form.custom_slug.as_deref(),
        description,
        sort_order,
        display_in_list: parse_checkbox(
            form.display_in_list.as_deref(),
            form.display_in_list_present.as_deref(),
            true,
        ),
        allow_posting: parse_checkbox(
            form.allow_posting.as_deref(),
            form.allow_posting_present.as_deref(),
            true,
        ),
        link_url,
    };
    match state.db.update_node(ctx.user_id, category_id, &input) {
        Ok(Ok(_)) => Redirect::to("/admin/forums?notice=category_updated").into_response(),
        Ok(Err("cycle")) => Redirect::to("/admin/forums?err=node_cycle").into_response(),
        Ok(Err("has_threads")) => {
            Redirect::to("/admin/forums?err=node_has_threads_type").into_response()
        }
        Ok(Err(_)) => Redirect::to("/admin/forums?err=category_invalid").into_response(),
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            Redirect::to("/admin/forums?err=category_exists").into_response()
        }
        Err(err) => db_error_response(&state, err, "update_node"),
    }
}

pub(crate) async fn admin_move_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ReorderCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let dir = if form.direction == "down" {
        "down"
    } else {
        "up"
    };
    match state.db.move_category_order(ctx.user_id, category_id, dir) {
        Ok(_) => Redirect::to("/admin/forums?notice=category_reordered").into_response(),
        Err(err) => db_error_response(&state, err, "move_category_order"),
    }
}

pub(crate) async fn admin_delete_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let move_to = form
        .move_to_category_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());
    match state.db.delete_category(ctx.user_id, category_id, move_to) {
        Ok(Ok(())) => Redirect::to("/admin/forums?notice=category_deleted").into_response(),
        Ok(Err(_)) => Redirect::to("/admin/forums?err=category_has_threads").into_response(),
        Err(err) => db_error_response(&state, err, "delete_category"),
    }
}

pub(crate) async fn admin_login_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if !state.db.has_admin().unwrap_or(false) {
        return Redirect::to("/install").into_response();
    }
    let (site_name, logo_url) = branded(&state);
    let ui = ui_text(&state);
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(AdminAccessTemplate {
        account_name: ui.sign_in.clone(),
        ui,
        mode: "login".into(),
        site_name,
        logo_url,
        is_admin: false,
        csrf_token: csrf_token.clone(),
        active_tab: "admin".into(),
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token)
}

pub(crate) async fn admin_login_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AdminLoginForm>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "auth", AUTH_RATE_LIMIT, AUTH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    if form.login.trim().len() > 254 || form.password.len() > 128 {
        return (StatusCode::UNAUTHORIZED, ui_text(&state).error_credentials).into_response();
    }
    match state.db.login_user(&form.login, &form.password) {
        Ok(Some(token)) => {
            if let Some(old_token) = session_token(&headers) {
                let _ = state.db.logout_user(&old_token);
            }
            let target = if state
                .db
                .session_context(&token)
                .ok()
                .flatten()
                .is_some_and(|ctx| ctx.actor().can_admin())
            {
                "/admin"
            } else {
                "/"
            };
            let res = clear_pre_auth_csrf_cookie(Redirect::to(target).into_response());
            session_cookie_response(res, &token)
        }
        Ok(None) => (StatusCode::UNAUTHORIZED, ui_text(&state).error_credentials).into_response(),
        Err(err) => {
            tracing::error!(?err, "failed to sign in user");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_sign_in,
            )
                .into_response()
        }
    }
}

pub(crate) async fn register_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !state.db.registration_open() {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_registration_closed,
        )
            .into_response();
    }
    let (site_name, logo_url) = branded(&state);
    let ui = ui_text(&state);
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(AdminAccessTemplate {
        account_name: ui.sign_in.clone(),
        ui,
        mode: "register".into(),
        site_name,
        logo_url,
        is_admin: false,
        csrf_token: csrf_token.clone(),
        active_tab: "register".into(),
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token)
}

pub(crate) async fn register_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<RegisterForm>,
) -> Response {
    if !state.db.registration_open() {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_registration_closed,
        )
            .into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "auth", AUTH_RATE_LIMIT, AUTH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let username = form.username.trim();
    let email = form.email.trim();
    if username.len() < 3
        || username.len() > 32
        || !username
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_username_invalid,
        )
            .into_response();
    }
    if !valid_email(email) {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_email_invalid).into_response();
    }
    if form.password.len() < 12
        || form.password.len() > 128
        || form.password != form.password_confirm
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_password_invalid,
        )
            .into_response();
    }
    match state.db.register_user(username, email, &form.password) {
        Ok(_) => {
            if let Some(old_token) = session_token(&headers) {
                let _ = state.db.logout_user(&old_token);
            }
            match state.db.login_user(username, &form.password) {
                Ok(Some(token)) => {
                    let res = clear_pre_auth_csrf_cookie(Redirect::to("/").into_response());
                    session_cookie_response(res, &token)
                }
                _ => clear_pre_auth_csrf_cookie(Redirect::to("/login").into_response()),
            }
        }
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            (StatusCode::CONFLICT, ui_text(&state).error_user_exists).into_response()
        }
        Err(err) => {
            tracing::error!(?err, "failed to register user");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_register,
            )
                .into_response()
        }
    }
}

pub(crate) fn valid_email(email: &str) -> bool {
    email.len() <= 254
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && domain.contains('.') && !email.chars().any(char::is_whitespace)
        })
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
    let name = form.forum_name.trim();
    let uploaded_logo = form
        .logo_upload_data
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_logo = if let Some(data_url) = uploaded_logo {
        match save_uploaded_logo(data_url) {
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
    let tagline = form
        .tagline
        .as_deref()
        .map(|s| s.trim().chars().take(160).collect::<String>())
        .unwrap_or(existing.tagline);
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

    let updated = ForumExtendedSettings {
        forum_name: name.to_string(),
        logo_url: resolved_logo,
        tagline,
        language: form.language,
        registration_open,
        announcement_text,
        announcement_style,
        new_account_cooldown_mins,
    };
    match state.db.save_extended_settings(ctx.user_id, &updated) {
        Ok(()) => Redirect::to("/admin/settings?notice=settings_saved").into_response(),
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

pub(crate) async fn resolve_report_action(
    State(state): State<AppState>,
    Path(report_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ResolveReportForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !ctx.actor().can_moderate() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_admin_session_expired,
        )
            .into_response();
    }
    let result = if form.resolution == "delete_post" {
        state
            .db
            .delete_post_and_resolve_report(report_id, ctx.user_id)
    } else {
        state
            .db
            .resolve_report(report_id, ctx.user_id, &form.resolution)
    };
    match result {
        Ok(_) => Redirect::to("/admin/moderation?notice=report_updated").into_response(),
        Err(err) => db_error_response(&state, err, "resolve_report"),
    }
}

pub(crate) async fn toggle_moderator_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MemberActionForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let enable = form.enable == "1";
    match state.db.set_user_moderator(target_id, ctx.user_id, enable) {
        Ok(Some(username)) => {
            let dest = if form.redirect.as_deref() == Some("profile") {
                format!("/u/{username}")
            } else {
                "/admin/members?notice=member_updated".to_string()
            };
            Redirect::to(&dest).into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "set_user_moderator"),
    }
}

pub(crate) async fn toggle_ban_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MemberActionForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !ctx.actor().can_moderate() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_admin_session_expired,
        )
            .into_response();
    }
    let ban = form.enable == "1";
    match state
        .db
        .set_user_banned(target_id, ctx.user_id, ctx.is_admin, ban)
    {
        Ok(Some(username)) => {
            let dest = if form.redirect.as_deref() == Some("profile") {
                format!("/u/{username}")
            } else {
                "/admin/members?notice=member_updated".to_string()
            };
            Redirect::to(&dest).into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "set_user_banned"),
    }
}

pub(crate) async fn revoke_user_sessions_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.revoke_user_sessions(target_id, ctx.user_id) {
        Ok(Some(_)) => Redirect::to("/admin/members?notice=sessions_revoked").into_response(),
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "revoke_user_sessions"),
    }
}

pub(crate) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LogoutForm>,
) -> Response {
    if let Some(token) = session_token(&headers) {
        if !state
            .db
            .validate_csrf(&token, &form.csrf_token)
            .unwrap_or(false)
        {
            return StatusCode::FORBIDDEN.into_response();
        }
        let _ = state.db.logout_user(&token);
    }
    clear_session_cookie(Redirect::to("/").into_response())
}

#[cfg(test)]
mod tests {
    use super::{detect_browser_language, valid_email, valid_node_link_url};
    use axum::http::{header::ACCEPT_LANGUAGE, HeaderMap, HeaderValue};

    #[test]
    fn validates_basic_emails() {
        assert!(valid_email("admin@example.com"));
        assert!(!valid_email("not-an-email"));
        assert!(!valid_email("user@localhost"));
        assert!(!valid_email("bad email@example.com"));
    }

    #[test]
    fn detects_browser_language_for_installer() {
        let mut h = HeaderMap::new();
        assert_eq!(detect_browser_language(&h), "en");

        h.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("tr-TR,tr;q=0.9,en-US;q=0.8"),
        );
        assert_eq!(detect_browser_language(&h), "tr");

        h.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("en-US,en;q=0.9,tr;q=0.8"),
        );
        assert_eq!(detect_browser_language(&h), "en");

        h.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("de-DE,de;q=0.9,tr;q=0.7"),
        );
        assert_eq!(detect_browser_language(&h), "tr");
    }

    #[test]
    fn validates_node_link_urls() {
        assert!(valid_node_link_url(
            "https://github.com/karacocukk/neoforum"
        ));
        assert!(valid_node_link_url("/wikipost"));
        assert!(!valid_node_link_url("javascript:alert(1)"));
        assert!(!valid_node_link_url(""));
    }
}
