use crate::web::{context::*, forms::*, templates::*};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use std::time::Instant;

pub(crate) async fn index_trending(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let threads = state.db.list_trending(None).unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        ui: ui_text(&state),
        active_tab: "trending".into(),
        page_title: ui_text(&state).latest_page_title,
        page_subtitle: ui_text(&state).latest_page_subtitle,
        active_category: None,
        threads,
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn new_posts_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let threads = state.db.list_new_posts().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        ui: ui_text(&state),
        active_tab: "new_posts".into(),
        page_title: ui_text(&state).new_posts_page_title,
        page_subtitle: ui_text(&state).new_posts_page_subtitle,
        active_category: None,
        threads,
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn unanswered_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let threads = state.db.list_unanswered().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        ui: ui_text(&state),
        active_tab: "unanswered".into(),
        page_title: ui_text(&state).unanswered_page_title,
        page_subtitle: ui_text(&state).unanswered_page_subtitle,
        active_category: None,
        threads,
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn wikipost_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let threads = state.db.list_wikiposts().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        ui: ui_text(&state),
        active_tab: "wikipost".into(),
        page_title: "WikiPost".into(),
        page_subtitle: ui_text(&state).wikipost_page_subtitle,
        active_category: None,
        threads,
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn forum_list_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(ForumsTemplate {
        ui: ui_text(&state),
        active_tab: "forums".into(),
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) fn parse_dot_id(slug_id: &str) -> i64 {
    slug_id
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

pub(crate) fn thread_redirect_url(slug: &str, id: i64, view: Option<&str>) -> String {
    if view == Some("reaction_score") {
        format!("/threads/{}.{}/?view=reaction_score", slug, id)
    } else {
        format!("/threads/{}.{}/", slug, id)
    }
}

pub(crate) async fn category_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
) -> Response {
    let cat_id = parse_dot_id(&slug_id);
    let cat = if cat_id > 0 {
        state.db.get_category_by_id(cat_id).ok().flatten()
    } else {
        state.db.get_category_by_slug(&slug_id).ok().flatten()
    };
    let Some(cat) = cat else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_category_not_found,
        )
            .into_response();
    };
    Redirect::permanent(&cat.url()).into_response()
}

pub(crate) async fn legacy_category_redirect(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Response {
    let Some(cat) = state.db.get_category_by_slug(&slug).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_category_not_found,
        )
            .into_response();
    };
    Redirect::permanent(&cat.url()).into_response()
}

pub(crate) async fn category_page(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let cat_id = parse_dot_id(&slug_id);
    let cat = if cat_id > 0 {
        state.db.get_category_by_id(cat_id).ok().flatten()
    } else {
        state.db.get_category_by_slug(&slug_id).ok().flatten()
    };
    let Some(cat) = cat else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_category_not_found,
        )
            .into_response();
    };

    let expected_segment = format!("{}.{}", cat.slug, cat.id);
    if slug_id != expected_segment {
        return Redirect::permanent(&cat.url()).into_response();
    }

    let threads = state.db.list_trending(Some(&cat.slug)).unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    let title = cat.name.clone();
    let subtitle = cat.description.clone();
    render_html(TrendingTemplate {
        ui: ui_text(&state),
        active_tab: "forums".into(),
        page_title: title,
        page_subtitle: subtitle,
        active_category: Some(cat),
        threads,
        categories,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn thread_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
) -> Response {
    let thread_id = parse_dot_id(&slug_id);
    let Some((id, slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response();
    };
    Redirect::permanent(&thread_redirect_url(&slug, id, q.view.as_deref())).into_response()
}

pub(crate) async fn legacy_thread_redirect(
    State(state): State<AppState>,
    Path(id_slug): Path<String>,
    Query(q): Query<ThreadSortQuery>,
) -> Response {
    let thread_id: i64 = id_slug
        .split('-')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let Some((id, slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response();
    };
    Redirect::permanent(&thread_redirect_url(&slug, id, q.view.as_deref())).into_response()
}

pub(crate) async fn thread_page(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let thread_id = parse_dot_id(&slug_id);
    let Some((id, canonical_slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response();
    };

    let expected_segment = format!("{}.{}", canonical_slug, id);
    if slug_id != expected_segment {
        return Redirect::permanent(&thread_redirect_url(&canonical_slug, id, q.view.as_deref()))
            .into_response();
    }

    let sort_by_reactions = q.view.as_deref() == Some("reaction_score");
    let Some((thread, posts)) = state
        .db
        .get_thread_and_posts(id, sort_by_reactions)
        .ok()
        .flatten()
    else {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response();
    };
    let stats = default_stats(&state.db);
    render_html(ThreadTemplate {
        ui: ui_text(&state),
        active_tab: "trending".into(),
        thread,
        posts,
        sort_by_reactions,
        stats,
        site_name: branded(&state).0,
        logo_url: branded(&state).1,
        is_admin: is_admin_session(&state, &headers),
        account_name: account_name(&state, &headers),
        csrf_token: current_csrf_token(&state, &headers),
        render_us: start.elapsed().as_micros(),
    })
}
