use crate::{
    db::ProfileUpdate,
    i18n::UiText,
    mail::{render_template, resolve_public_base_url, send_email, TemplateVars},
    models::{NewReplyForm, NewThreadForm, ReactForm},
    security::{client_ip, rate_limited_response, remove_uploaded_avatar, save_uploaded_avatar},
    web::{admin::valid_email, context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

const POST_RATE_LIMIT: usize = 12;
const POST_RATE_WINDOW: Duration = Duration::from_secs(300);
const REACT_RATE_LIMIT: usize = 45;
const REACT_RATE_WINDOW: Duration = Duration::from_secs(60);
const SEARCH_RATE_LIMIT: usize = 60;
const SEARCH_RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_TITLE_CHARS: usize = 160;
const MAX_PREFIX_CHARS: usize = 32;
const MAX_THREAD_BODY_CHARS: usize = 32_000;
const MAX_REPLY_BODY_CHARS: usize = 16_000;
const MAX_SEARCH_CHARS: usize = 120;

pub(crate) async fn new_thread_form(
    State(state): State<AppState>,
    Query(q): Query<NewThreadQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    if chrome.session.user_id.is_none() {
        return Redirect::to("/login").into_response();
    }
    let categories = match state.db.list_postable_forums_for(chrome.session.actor()) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "new_thread_categories"),
    };
    let stats = default_stats(&state.db);
    let selected = q
        .cat
        .unwrap_or_else(|| categories.first().map(|c| c.id).unwrap_or(1));
    render_html(NewThreadTemplate {
        ui: chrome.ui,
        active_tab: "new".into(),
        categories,
        stats,
        selected_category_id: selected,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn create_thread_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<NewThreadForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    let user_id = ctx.user_id;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if let Some(remaining_secs) = state.db.new_account_cooldown_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_new_account_cooldown,
        );
    }
    let actor = ctx.actor();
    let mail_cfg = state.db.mail_settings();
    if mail_cfg.is_enabled()
        && mail_cfg.require_email_verification
        && !actor.can_moderate()
        && !state.db.is_user_email_verified(user_id).unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_email_verification_required,
        )
            .into_response();
    }
    match state.db.can_post_in_category_for(form.category_id, actor) {
        Ok(true) => {}
        Ok(false) => {
            return (
                StatusCode::FORBIDDEN,
                ui_text(&state).error_forum_posting_disabled,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "can_post_in_category"),
    }
    let title = form.title.trim();
    let body = form.body.trim();
    if title.chars().count() < 4 || body.chars().count() < 4 {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_title_body_short,
        )
            .into_response();
    }
    let prefix_too_long = form
        .prefix
        .as_deref()
        .is_some_and(|p| p.trim().chars().count() > MAX_PREFIX_CHARS);
    if title.chars().count() > MAX_TITLE_CHARS
        || body.chars().count() > MAX_THREAD_BODY_CHARS
        || prefix_too_long
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    let is_wiki = form.is_wiki.as_deref() == Some("on");
    match state.db.create_thread(
        form.category_id,
        user_id,
        title,
        form.prefix.as_deref(),
        body,
        is_wiki,
    ) {
        Ok((id, slug)) => Redirect::to(&format!("/threads/{}.{}/", slug, id)).into_response(),
        Err(err) => db_error_response(&state, err, "create_thread"),
    }
}

pub(crate) async fn add_reply_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<NewReplyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_reply,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_reply,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let actor = ctx.actor();
    let can_moderate = actor.can_moderate();
    let csrf_token = ctx.csrf_token;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.can_reply_in_thread_for(thread_id, actor) {
        Ok(Some((false, _))) | Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Ok(Some((true, false))) => {
            return (
                StatusCode::FORBIDDEN,
                ui_text(&state).error_forum_reply_disabled,
            )
                .into_response();
        }
        Ok(Some((true, true))) => {}
        Err(err) => return db_error_response(&state, err, "can_reply_in_thread_for"),
    }
    let mail_cfg = state.db.mail_settings();
    if mail_cfg.is_enabled()
        && mail_cfg.require_email_verification
        && !can_moderate
        && !state.db.is_user_email_verified(user_id).unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_email_verification_required,
        )
            .into_response();
    }
    match state.db.is_thread_locked(thread_id) {
        Ok(Some(true)) => {
            return (StatusCode::FORBIDDEN, ui_text(&state).error_thread_locked).into_response();
        }
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Ok(Some(false)) => {}
        Err(err) => return db_error_response(&state, err, "check_thread_locked"),
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if let Some(remaining_secs) = state.db.new_account_cooldown_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_new_account_cooldown,
        );
    }
    let body = form.body.trim();
    if body.chars().count() < 2 {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_reply_empty).into_response();
    }
    if body.chars().count() > MAX_REPLY_BODY_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    match state.db.add_reply(thread_id, user_id, body) {
        Ok(post) => render_html(PostPartial {
            ui: ui_text(&state),
            post,
            can_moderate,
            csrf_token,
        }),
        Err(err) => db_error_response(&state, err, "add_reply"),
    }
}

pub(crate) async fn react_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ReactForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_view_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "react", REACT_RATE_LIMIT, REACT_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    match state.db.react_to_post(post_id, &form.kind) {
        Ok(reactions) => {
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let reaction_summary =
                crate::i18n::format_reaction_count(total_reactions, &ui_text(&state).locale);
            render_html(ReactionsPartial {
                post_id,
                total_reactions,
                reaction_summary,
                reactions,
            })
        }
        Err(err) => db_error_response(&state, err, "react_to_post"),
    }
}

pub(crate) async fn preview_htmx(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let actor = load_page_chrome(&state, &headers).session.actor();
    if !state.db.can_view_thread(thread_id, actor).unwrap_or(false) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.get_thread_preview(thread_id) {
        Ok(Some(preview)) => render_html(PreviewPartial {
            ui: ui_text(&state),
            preview,
        }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "get_thread_preview"),
    }
}

pub(crate) async fn search_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "search", SEARCH_RATE_LIMIT, SEARCH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let actor = load_page_chrome(&state, &headers).session.actor();
    let query: String =
        q.q.unwrap_or_default()
            .trim()
            .chars()
            .take(MAX_SEARCH_CHARS)
            .collect();
    let hits = if query.chars().count() >= 2 {
        match state.db.search_fts_for(&query, actor) {
            Ok(v) => v,
            Err(err) => return db_error_response(&state, err, "search_fts"),
        }
    } else {
        Vec::new()
    };
    render_html(SearchPartial {
        ui: ui_text(&state),
        query,
        hits,
    })
}

fn require_moderator_csrf(
    state: &AppState,
    headers: &HeaderMap,
    submitted_csrf: &str,
) -> Result<i64, Box<Response>> {
    let Some(token) = session_token(headers) else {
        return Err(Box::new(Redirect::to("/login").into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to("/login").into_response()));
    };
    if !ctx.actor().can_moderate() {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    if !state
        .db
        .validate_csrf(&token, submitted_csrf)
        .unwrap_or(false)
    {
        return Err(Box::new(
            (StatusCode::FORBIDDEN, ui_text(state).error_csrf_invalid).into_response(),
        ));
    }
    Ok(ctx.user_id)
}

pub(crate) async fn toggle_pin_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let actor_id = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    match state.db.toggle_thread_pin(thread_id, actor_id) {
        Ok(Some((slug, _))) => {
            Redirect::to(&format!("/threads/{}.{}/", slug, thread_id)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "toggle_thread_pin"),
    }
}

pub(crate) async fn toggle_lock_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let actor_id = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    match state.db.toggle_thread_lock(thread_id, actor_id) {
        Ok(Some((slug, _))) => {
            Redirect::to(&format!("/threads/{}.{}/", slug, thread_id)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "toggle_thread_lock"),
    }
}

pub(crate) async fn delete_thread_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let actor_id = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    match state.db.delete_thread(thread_id, actor_id) {
        Ok(Some((cat_id, cat_slug))) => {
            Redirect::to(&format!("/forums/{}.{}/", cat_slug, cat_id)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "delete_thread"),
    }
}

pub(crate) async fn delete_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let actor_id = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    match state.db.delete_post(post_id, actor_id) {
        Ok(Some((thread_id, slug))) => {
            Redirect::to(&format!("/threads/{}.{}/", slug, thread_id)).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "delete_post"),
    }
}

pub(crate) async fn edit_post_form(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    if actor.user_id.is_none() {
        return Redirect::to("/login").into_response();
    }
    let editable = match state.db.get_post_for_edit(post_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_for_edit"),
    };
    if !actor.can_edit_post(editable.author_id, editable.thread_locked) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let stats = default_stats(&state.db);
    render_html(EditPostTemplate {
        ui: chrome.ui,
        active_tab: "trending".into(),
        editable,
        stats,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn edit_post_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<EditPostForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let editable = match state.db.get_post_for_edit(post_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_for_edit"),
    };
    let actor = ctx.actor();
    if !actor.can_edit_post(editable.author_id, editable.thread_locked) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let body = form.body.trim();
    if body.chars().count() < 2 {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_reply_empty).into_response();
    }
    if body.chars().count() > MAX_THREAD_BODY_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    let is_mod_edit = editable.author_id != ctx.user_id;
    match state
        .db
        .update_post_body(post_id, ctx.user_id, body, is_mod_edit)
    {
        Ok(Some(_)) => Redirect::to(&format!("/posts/{post_id}")).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "update_post_body"),
    }
}

pub(crate) async fn update_signature_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SignatureForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    let user_id = ctx.user_id;
    let username = ctx.username;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let sig = form.signature.trim();
    if sig.chars().count() > 160 || sig.chars().any(char::is_control) {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    match state.db.update_user_signature(user_id, sig) {
        Ok(()) => Redirect::to(&format!("/u/{username}")).into_response(),
        Err(err) => db_error_response(&state, err, "update_user_signature"),
    }
}

pub(crate) async fn toggle_bookmark_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "react", REACT_RATE_LIMIT, REACT_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !state
        .db
        .can_view_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.toggle_bookmark(user_id, post_id) {
        Ok(Some(is_bookmarked)) => render_html(BookmarkBtnPartial {
            ui: ui_text(&state),
            post_id,
            is_bookmarked,
        }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "toggle_bookmark"),
    }
}

pub(crate) async fn report_post_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !state
        .db
        .can_view_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.create_post_report(post_id, user_id, "") {
        Ok(true) => render_html(ReportBtnPartial {
            ui: ui_text(&state),
        }),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "create_post_report"),
    }
}

fn account_notice_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("profile_saved") => ui.account_notice_profile_saved.clone(),
        Some("email_saved") => ui.account_notice_email_saved.clone(),
        Some("password_saved") => ui.account_notice_password_saved.clone(),
        Some("other_sessions_revoked") => ui.account_notice_sessions_revoked.clone(),
        Some("verification_sent") => ui.account_notice_verification_sent.clone(),
        Some("email_verified") => ui.account_notice_email_verified.clone(),
        _ => String::new(),
    }
}

fn account_error_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("avatar_invalid") => ui.account_err_avatar_invalid.clone(),
        Some("website_invalid") => ui.account_err_website_invalid.clone(),
        Some("email_invalid") => ui.error_email_invalid.clone(),
        Some("email_taken") => ui.error_user_exists.clone(),
        Some("wrong_password") => ui.account_err_wrong_password.clone(),
        Some("password_invalid") => ui.error_password_invalid.clone(),
        Some("mail_disabled") => ui.mail_err_disabled.clone(),
        Some("mail_failed") => ui.mail_err_send_failed.clone(),
        _ => String::new(),
    }
}

pub(crate) async fn account_profile_page(
    State(state): State<AppState>,
    Query(query): Query<AccountQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let Some(user_id) = chrome.session.user_id else {
        return Redirect::to("/login").into_response();
    };
    let profile = match state.db.get_account_profile(user_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Redirect::to("/login").into_response(),
        Err(err) => return db_error_response(&state, err, "account_profile"),
    };
    let notice_text = account_notice_text(&chrome.ui, query.notice.as_deref());
    let error_text = account_error_text(&chrome.ui, query.err.as_deref());
    render_html(AccountProfileTemplate {
        ui: chrome.ui,
        active_tab: "account".into(),
        profile,
        notice_text,
        error_text,
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn update_account_profile_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AccountProfileForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let website = form.website.trim();
    if !website.is_empty()
        && (!website.starts_with("https://")
            || website.len() > 200
            || website.chars().any(char::is_control))
    {
        return Redirect::to("/account?err=website_invalid").into_response();
    }
    let clear_avatar = form.remove_avatar.as_deref() == Some("1");
    let uploaded_avatar = if clear_avatar {
        remove_uploaded_avatar(ctx.user_id);
        None
    } else if let Some(data_url) = form
        .avatar_upload_data
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match save_uploaded_avatar(ctx.user_id, data_url) {
            Ok(path) => Some(path),
            Err(_) => return Redirect::to("/account?err=avatar_invalid").into_response(),
        }
    } else {
        None
    };
    let bio: String = form.bio.trim().chars().take(240).collect();
    let location: String = form.location.trim().chars().take(80).collect();
    let signature: String = form.signature.trim().chars().take(160).collect();
    match state.db.update_user_profile(
        ctx.user_id,
        &ProfileUpdate {
            new_avatar_url: uploaded_avatar.as_deref(),
            clear_avatar,
            bio: &bio,
            location: &location,
            website,
            signature: &signature,
        },
    ) {
        Ok(()) => Redirect::to("/account?notice=profile_saved").into_response(),
        Err(err) => db_error_response(&state, err, "update_user_profile"),
    }
}

pub(crate) async fn account_security_page(
    State(state): State<AppState>,
    Query(query): Query<AccountQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let Some(user_id) = chrome.session.user_id else {
        return Redirect::to("/login").into_response();
    };
    let profile = match state.db.get_account_profile(user_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Redirect::to("/login").into_response(),
        Err(err) => return db_error_response(&state, err, "account_security"),
    };
    let notice_text = account_notice_text(&chrome.ui, query.notice.as_deref());
    let error_text = account_error_text(&chrome.ui, query.err.as_deref());
    let mail_enabled = state.db.mail_settings().is_enabled();
    render_html(AccountSecurityTemplate {
        ui: chrome.ui,
        active_tab: "account".into(),
        profile,
        mail_enabled,
        notice_text,
        error_text,
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn update_account_email_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AccountEmailForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let email = form.email.trim();
    if !valid_email(email) {
        return Redirect::to("/account/security?err=email_invalid").into_response();
    }
    match state
        .db
        .update_user_email(ctx.user_id, &form.current_password, email)
    {
        Ok(Ok(())) => {
            let mail_cfg = state.db.mail_settings();
            if mail_cfg.is_enabled() {
                if let Ok(raw_tok) = state
                    .db
                    .create_auth_token(ctx.user_id, "email_verify", 1440)
                {
                    let base_url = resolve_public_base_url(&mail_cfg.site_base_url, &headers);
                    let action_url = format!("{base_url}/verify-email/{raw_tok}");
                    let (forum_name, _) = branded(&state);
                    let db_clone = state.db.clone();
                    let uname = ctx.username.clone();
                    let target_email = email.to_string();
                    tokio::spawn(async move {
                        if let Ok(tpl) = db_clone.get_email_template("email_verification") {
                            let rendered = render_template(
                                &tpl,
                                &TemplateVars {
                                    forum_name: &forum_name,
                                    site_url: &base_url,
                                    username: &uname,
                                    email: &target_email,
                                    action_url: &action_url,
                                    expires_minutes: 1440,
                                },
                            );
                            match send_email(&mail_cfg, &target_email, &rendered).await {
                                Ok(()) => db_clone.record_mail_log(
                                    "email_verification",
                                    &target_email,
                                    &mail_cfg.provider,
                                    "sent",
                                    "",
                                ),
                                Err(err) => db_clone.record_mail_log(
                                    "email_verification",
                                    &target_email,
                                    &mail_cfg.provider,
                                    "failed",
                                    &err,
                                ),
                            }
                        }
                    });
                }
            }
            Redirect::to("/account/security?notice=email_saved").into_response()
        }
        Ok(Err("wrong_password")) => {
            Redirect::to("/account/security?err=wrong_password").into_response()
        }
        Ok(Err("email_taken")) => Redirect::to("/account/security?err=email_taken").into_response(),
        Ok(Err(_)) => Redirect::to("/account/security?err=email_invalid").into_response(),
        Err(err) => db_error_response(&state, err, "update_user_email"),
    }
}

pub(crate) async fn resend_verification_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) = state.rate_limiter.check(
        &format!("{ip}:verify:{}", ctx.user_id),
        "verify_mail",
        3,
        Duration::from_secs(900),
    ) {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let mail_cfg = state.db.mail_settings();
    if !mail_cfg.is_enabled() {
        return Redirect::to("/account/security?err=mail_disabled").into_response();
    }
    let Some((username, email, verified)) =
        state.db.user_email_and_name(ctx.user_id).ok().flatten()
    else {
        return Redirect::to("/account/security").into_response();
    };
    if verified || email.trim().is_empty() {
        return Redirect::to("/account/security?notice=email_verified").into_response();
    }
    let raw_tok = match state
        .db
        .create_auth_token(ctx.user_id, "email_verify", 1440)
    {
        Ok(t) => t,
        Err(err) => return db_error_response(&state, err, "create_email_verify_token"),
    };
    let base_url = resolve_public_base_url(&mail_cfg.site_base_url, &headers);
    let action_url = format!("{base_url}/verify-email/{raw_tok}");
    let (forum_name, _) = branded(&state);
    let tpl = match state.db.get_email_template("email_verification") {
        Ok(t) => t,
        Err(err) => return db_error_response(&state, err, "get_email_template"),
    };
    let rendered = render_template(
        &tpl,
        &TemplateVars {
            forum_name: &forum_name,
            site_url: &base_url,
            username: &username,
            email: &email,
            action_url: &action_url,
            expires_minutes: 1440,
        },
    );
    match send_email(&mail_cfg, &email, &rendered).await {
        Ok(()) => {
            state
                .db
                .record_mail_log("email_verification", &email, &mail_cfg.provider, "sent", "");
            Redirect::to("/account/security?notice=verification_sent").into_response()
        }
        Err(err) => {
            state.db.record_mail_log(
                "email_verification",
                &email,
                &mail_cfg.provider,
                "failed",
                &err,
            );
            Redirect::to("/account/security?err=mail_failed").into_response()
        }
    }
}

pub(crate) async fn change_account_password_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AccountPasswordForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if form.new_password.len() < 12
        || form.new_password.len() > 128
        || form.new_password != form.confirm_password
    {
        return Redirect::to("/account/security?err=password_invalid").into_response();
    }
    match state.db.change_user_password(
        ctx.user_id,
        &token,
        &form.current_password,
        &form.new_password,
    ) {
        Ok(Ok(())) => Redirect::to("/account/security?notice=password_saved").into_response(),
        Ok(Err("wrong_password")) => {
            Redirect::to("/account/security?err=wrong_password").into_response()
        }
        Ok(Err(_)) => Redirect::to("/account/security?err=password_invalid").into_response(),
        Err(err) => db_error_response(&state, err, "change_user_password"),
    }
}

pub(crate) async fn revoke_other_sessions_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.revoke_other_user_sessions(ctx.user_id, &token) {
        Ok(_) => Redirect::to("/account/security?notice=other_sessions_revoked").into_response(),
        Err(err) => db_error_response(&state, err, "revoke_other_user_sessions"),
    }
}
