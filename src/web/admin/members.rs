use super::{
    require_admin_post, require_admin_session, resolve_error_text, resolve_notice_text,
    urlencode_param,
};
use crate::{
    models::{ForumModeratorOption, Pagination},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::collections::HashMap;

const ADMIN_MEMBERS_PER_PAGE: usize = 25;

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
        state.url("/admin/members"),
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
        .map(|m| m.open_reports + m.pending_approvals)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminMembersTemplate {
        ui,
        base_path: state.base_path.clone(),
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

pub(crate) async fn forum_moderation_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(target_id): Path<i64>,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let target = match state.db.forum_moderator_target(target_id) {
        Ok(Some(target)) if !target.is_admin => target,
        Ok(Some(_)) => return StatusCode::FORBIDDEN.into_response(),
        Ok(None) => {
            return (StatusCode::NOT_FOUND, ui.error_user_not_found.clone()).into_response();
        }
        Err(err) => return db_error_response(&state, err, "forum_moderator_target"),
    };
    let selected: std::collections::HashSet<i64> = state
        .db
        .forum_moderator_category_ids(target_id)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let categories = state
        .db
        .list_categories()
        .unwrap_or_default()
        .into_iter()
        .filter(|category| category.is_forum())
        .map(|category| ForumModeratorOption {
            id: category.id,
            label: category.option_label(),
            selected: selected.contains(&category.id),
        })
        .collect();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports + m.pending_approvals)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminMemberForumModerationTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "members".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        target,
        categories,
    })
}

pub(crate) async fn update_forum_moderation_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let csrf_token = form.get("csrf_token").cloned().unwrap_or_default();
    let ctx = match require_admin_post(&state, &headers, &csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let make_global = form
        .get("global_moderator")
        .is_some_and(|value| value == "1");
    let category_ids: Vec<i64> = form
        .iter()
        .filter(|(key, value)| key.starts_with("scope_") && value.as_str() == "1")
        .filter_map(|(key, _)| key.strip_prefix("scope_").and_then(|id| id.parse().ok()))
        .collect();
    match state
        .db
        .set_user_moderation_profile(target_id, ctx.user_id, make_global, &category_ids)
    {
        Ok(Some(_)) => Redirect::to(&state.url(&format!(
            "/admin/members/{target_id}/forum-moderation?notice=forum_scopes_updated"
        )))
        .into_response(),
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "set_user_forum_moderator_scopes"),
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
            Redirect::to(&state.url(&dest)).into_response()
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
            Redirect::to(&state.url(&dest)).into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "set_user_banned"),
    }
}

pub(crate) async fn mute_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MemberModerationNoteForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state
        .db
        .mute_user(target_id, ctx.user_id, form.days.unwrap_or(1), &form.reason)
    {
        Ok(true) => {
            Redirect::to(&state.url("/admin/members?notice=member_updated")).into_response()
        }
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "mute_user"),
    }
}

pub(crate) async fn unmute_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.unmute_user(target_id, ctx.user_id) {
        Ok(_) => Redirect::to(&state.url("/admin/members?notice=member_updated")).into_response(),
        Err(err) => db_error_response(&state, err, "unmute_user"),
    }
}

pub(crate) async fn warn_action(
    State(state): State<AppState>,
    Path(target_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MemberModerationNoteForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    match state.db.warn_user(target_id, ctx.user_id, &form.reason) {
        Ok(true) => {
            Redirect::to(&state.url("/admin/members?notice=member_updated")).into_response()
        }
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "warn_user"),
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
        Ok(Some(_)) => {
            Redirect::to(&state.url("/admin/members?notice=sessions_revoked")).into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "revoke_user_sessions"),
    }
}

pub(crate) async fn clean_spam_action(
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
            Redirect::to(&state.url("/admin/members?notice=spam_cleaned")).into_response()
        }
        Ok(None) => StatusCode::FORBIDDEN.into_response(),
        Err(err) => db_error_response(&state, err, "clean_spam_user"),
    }
}
