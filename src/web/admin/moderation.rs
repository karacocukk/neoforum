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
    if !ctx.actor().can_moderate() {
        return Redirect::to(&state.url("/")).into_response();
    }
    let is_admin = ctx.actor().can_admin();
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
            state.url("/admin/moderation"),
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
            Pagination::build(
                Some(1),
                0,
                ADMIN_LOGS_PER_PAGE,
                state.url("/admin/moderation"),
                "",
            ),
        )
    };
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminModerationTemplate {
        ui,
        base_path: state.base_path.clone(),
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
        Ok(_) => {
            Redirect::to(&state.url("/admin/moderation?notice=report_updated")).into_response()
        }
        Err(err) => db_error_response(&state, err, "resolve_report"),
    }
}
