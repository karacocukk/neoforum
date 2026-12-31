use super::{format_audit_rows, resolve_error_text, resolve_notice_text};
use crate::{
    models::Pagination,
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};

const ADMIN_LOGS_PER_PAGE: usize = 25;

pub(crate) async fn admin_moderation_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminModerationQuery>,
) -> Response {
    render_moderation_page(State(state), headers, Query(query), "reports").await
}

pub(crate) async fn admin_moderation_section_page(
    Path(section): Path<String>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminModerationQuery>,
) -> Response {
    let section = match section.as_str() {
        "queue" => "queue",
        "trash" => "trash",
        "audit" => "audit",
        _ => "reports",
    };
    render_moderation_page(State(state), headers, Query(query), section).await
}

async fn render_moderation_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminModerationQuery>,
    settings_section: &str,
) -> Response {
    let Some(token) = session_token(&headers) else {
        let path = if state.db.has_admin().unwrap_or(false) {
            "/admin/login"
        } else {
            "/install"
        };
        return Redirect::to(&state.url(path)).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !ctx.actor().can_moderate_some_forum() {
        return Redirect::to(&state.url("/")).into_response();
    }
    let is_admin = ctx.actor().can_admin();
    let scope_ids = if ctx.is_admin || ctx.is_moderator {
        None
    } else {
        Some(
            state
                .db
                .forum_moderator_category_ids(ctx.user_id)
                .unwrap_or_default(),
        )
    };
    let scope = scope_ids.as_deref();
    if settings_section == "audit" && !is_admin {
        return Redirect::to(&state.url("/admin/settings/moderation/reports")).into_response();
    }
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
        .list_reports_filtered_scoped(&report_status, 40, scope)
        .unwrap_or_default();
    let pending_posts = state
        .db
        .list_pending_posts_scoped(50, scope)
        .unwrap_or_default();
    let trashed_threads = state
        .db
        .list_trashed_threads_scoped(50, scope)
        .unwrap_or_default();
    let trashed_posts = state
        .db
        .list_trashed_posts_scoped(50, scope)
        .unwrap_or_default();
    let audit_base = if settings_section == "audit" {
        "/admin/settings/moderation/audit"
    } else {
        "/admin/moderation"
    };
    let (audit_logs, pagination) = if is_admin {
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
            state.url(audit_base),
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
        (format_audit_rows(raw_logs, &ui), pagination)
    } else {
        (
            Vec::new(),
            Pagination::build(Some(1), 0, ADMIN_LOGS_PER_PAGE, state.url(audit_base), ""),
        )
    };
    let open_reports_count = state.db.count_open_reports_scoped(scope).unwrap_or(0)
        + state.db.count_pending_approvals_scoped(scope).unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminModerationTemplate {
        ui,
        base_path: state.base_path.clone(),
        settings_section: settings_section.to_string(),
        section: if is_admin {
            "moderation".into()
        } else {
            "moderation_mod".into()
        },
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        reports,
        report_status,
        pending_posts,
        trashed_threads,
        trashed_posts,
        is_admin,
        audit_logs,
        log_filter,
        pagination,
    })
}

pub(crate) async fn resolve_report_action(
    State(state): State<AppState>,
    Path(report_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ResolveReportForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !ctx.actor().can_moderate_some_forum() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !ctx.is_admin
        && !ctx.is_moderator
        && !state
            .db
            .user_moderates_report(ctx.user_id, report_id)
            .unwrap_or(false)
    {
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
        Ok(_) => {
            Redirect::to(&state.url("/admin/settings/moderation/reports?notice=report_updated"))
                .into_response()
        }
        Err(err) => db_error_response(&state, err, "resolve_report"),
    }
}

pub(crate) async fn restore_trashed_thread_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match crate::web::actions::require_moderator_csrf(&state, &headers, &form.csrf_token)
    {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !crate::web::actions::can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.restore_thread(thread_id, ctx.user_id) {
        Ok(Some(_)) => {
            Redirect::to(&state.url("/admin/settings/moderation/trash?notice=thread_restored"))
                .into_response()
        }
        Ok(None) => Redirect::to(&state.url("/admin/settings/moderation/trash")).into_response(),
        Err(err) => db_error_response(&state, err, "restore_thread"),
    }
}

pub(crate) async fn purge_trashed_thread_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match super::require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.purge_thread(thread_id, ctx.user_id) {
        Ok(true) => {
            Redirect::to(&state.url("/admin/settings/moderation/trash?notice=thread_purged"))
                .into_response()
        }
        Ok(false) => Redirect::to(&state.url("/admin/settings/moderation/trash")).into_response(),
        Err(err) => db_error_response(&state, err, "purge_thread"),
    }
}

pub(crate) async fn restore_trashed_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match crate::web::actions::require_moderator_csrf(&state, &headers, &form.csrf_token)
    {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !crate::web::actions::can_moderate_post(&state, &ctx, post_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.restore_post(post_id, ctx.user_id) {
        Ok(Some(_)) => {
            Redirect::to(&state.url("/admin/settings/moderation/trash?notice=post_restored"))
                .into_response()
        }
        Ok(None) => {
            Redirect::to(&state.url("/admin/settings/moderation/trash?err=restore_thread_first"))
                .into_response()
        }
        Err(err) => db_error_response(&state, err, "restore_post"),
    }
}

pub(crate) async fn purge_trashed_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match super::require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.purge_post(post_id, ctx.user_id) {
        Ok(true) => Redirect::to(&state.url("/admin/settings/moderation/trash?notice=post_purged"))
            .into_response(),
        Ok(false) => Redirect::to(&state.url("/admin/settings/moderation/trash")).into_response(),
        Err(err) => db_error_response(&state, err, "purge_post"),
    }
}

pub(crate) async fn approve_pending_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match crate::web::actions::require_moderator_csrf(&state, &headers, &form.csrf_token)
    {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !crate::web::actions::can_moderate_post(&state, &ctx, post_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.approve_pending_post(post_id, ctx.user_id) {
        Ok(Some(_)) => {
            Redirect::to(&state.url("/admin/settings/moderation/queue?notice=post_approved"))
                .into_response()
        }
        Ok(None) => Redirect::to(&state.url("/admin/settings/moderation/queue")).into_response(),
        Err(err) => db_error_response(&state, err, "approve_pending_post"),
    }
}

pub(crate) async fn reject_pending_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match crate::web::actions::require_moderator_csrf(&state, &headers, &form.csrf_token)
    {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !crate::web::actions::can_moderate_post(&state, &ctx, post_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.reject_pending_post(post_id, ctx.user_id) {
        Ok(true) => {
            Redirect::to(&state.url("/admin/settings/moderation/queue?notice=post_rejected"))
                .into_response()
        }
        Ok(false) => Redirect::to(&state.url("/admin/settings/moderation/queue")).into_response(),
        Err(err) => db_error_response(&state, err, "reject_pending_post"),
    }
}

pub(crate) async fn clean_spam_from_queue_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
    match state
        .db
        .clean_spam_user(target_id, ctx.user_id, ctx.is_admin)
    {
        Ok(Some(_)) => {
            Redirect::to(&state.url("/admin/settings/moderation/queue?notice=spam_cleaned"))
                .into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "clean_spam_from_queue"),
    }
}
