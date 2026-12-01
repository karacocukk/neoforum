use crate::{db::Db, i18n::UiText, models::ForumStats};
use askama::Template;
use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use std::time::Instant;

const SESSION_COOKIE: &str = "neoforum_session";

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) db: Db,
}

impl AppState {
    pub(crate) fn new(db: Db) -> Self {
        Self { db }
    }
}

pub(crate) fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == SESSION_COOKIE).then(|| value.to_string())
        })
}

pub(crate) fn session_cookie_response(mut response: Response, token: &str) -> Response {
    let secure = if std::env::var("NEOFORUM_COOKIE_SECURE").as_deref() == Ok("1") {
        "; Secure"
    } else {
        ""
    };
    let value = format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=1209600{secure}"
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

pub(crate) fn clear_session_cookie(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static("neoforum_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    );
    response
}

pub(crate) fn branded(state: &AppState) -> (String, String) {
    state
        .db
        .forum_settings()
        .unwrap_or_else(|_| ("NeoForum".into(), String::new()))
}

pub(crate) fn ui_text(state: &AppState) -> UiText {
    UiText::new(&state.db.forum_language())
}

pub(crate) fn default_stats(db: &Db) -> ForumStats {
    db.get_stats().unwrap_or(ForumStats {
        total_threads: 0,
        total_posts: 0,
        total_users: 0,
        unanswered_threads: 0,
    })
}

pub(crate) fn is_admin_session(state: &AppState, headers: &HeaderMap) -> bool {
    session_token(headers)
        .and_then(|token| state.db.session_context(&token).ok().flatten())
        .is_some_and(|(_, _, is_admin, _)| is_admin)
}

pub(crate) fn account_name(state: &AppState, headers: &HeaderMap) -> String {
    session_token(headers)
        .and_then(|token| state.db.session_context(&token).ok().flatten())
        .map(|(_, username, _, _)| username)
        .unwrap_or_else(|| ui_text(state).sign_in)
}

pub(crate) fn current_csrf_token(state: &AppState, headers: &HeaderMap) -> String {
    session_token(headers)
        .and_then(|token| state.db.session_context(&token).ok().flatten())
        .map(|(_, _, _, csrf)| csrf)
        .unwrap_or_default()
}

pub(crate) fn render_html<T: Template>(tmpl: T) -> Response {
    match tmpl.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Template render error: {}", err),
        )
            .into_response(),
    }
}

pub(crate) async fn timing_middleware(req: axum::extract::Request, next: Next) -> Response {
    let start = Instant::now();
    let mut res = next.run(req).await;
    let micros = start.elapsed().as_micros();
    if let Ok(val) = HeaderValue::from_str(&format!("{}us", micros)) {
        res.headers_mut().insert("X-Response-Time", val);
    }
    res
}

pub(crate) async fn installation_guard(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let installer_path = path == "/install" || path == "/admin/setup";
    let static_asset = path.starts_with("/static/");
    if !installer_path && !static_asset && !state.db.has_admin().unwrap_or(false) {
        return Redirect::to("/install").into_response();
    }
    next.run(req).await
}
