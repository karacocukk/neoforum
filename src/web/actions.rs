use crate::{
    models::{NewReplyForm, NewThreadForm, ReactForm},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::time::Instant;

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
    let categories = match state.db.list_categories() {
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
    headers: HeaderMap,
    Form(form): Form<NewThreadForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    let Some((user_id, _, _, _)) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if form.title.trim().len() < 4 || form.body.trim().len() < 4 {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_title_body_short,
        )
            .into_response();
    }
    let is_wiki = form.is_wiki.as_deref() == Some("on");
    match state.db.create_thread(
        form.category_id,
        user_id,
        &form.title,
        form.prefix.as_deref(),
        &form.body,
        is_wiki,
    ) {
        Ok((id, slug)) => Redirect::to(&format!("/threads/{}.{}/", slug, id)).into_response(),
        Err(err) => db_error_response(&state, err, "create_thread"),
    }
}

pub(crate) async fn add_reply_htmx(
    State(state): State<AppState>,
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
    let Some((user_id, _, _, _)) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_reply,
        )
            .into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if form.body.trim().len() < 2 {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_reply_empty).into_response();
    }
    match state.db.add_reply(thread_id, user_id, &form.body) {
        Ok(post) => render_html(PostPartial {
            ui: ui_text(&state),
            post,
        }),
        Err(err) => db_error_response(&state, err, "add_reply"),
    }
}

pub(crate) async fn react_htmx(
    State(state): State<AppState>,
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
    if state.db.session_context(&token).ok().flatten().is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    }
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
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
) -> Response {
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
    Query(q): Query<SearchQuery>,
) -> Response {
    let query = q.q.unwrap_or_default().trim().to_string();
    let hits = if query.len() >= 2 {
        match state.db.search_fts(&query) {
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
