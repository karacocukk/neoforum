use crate::{
    i18n::UiText,
    security::{
        attach_pre_auth_csrf_cookie, clear_pre_auth_csrf_cookie, client_ip, is_valid_username,
        password_meets_policy, pre_auth_csrf_token, rate_limited_response, save_uploaded_logo,
        verify_pre_auth_csrf,
    },
    web::{auth::valid_email, context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::{net::SocketAddr, time::Duration};

const AUTH_RATE_LIMIT: usize = 10;
const AUTH_RATE_WINDOW: Duration = Duration::from_secs(300);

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
        return Redirect::to(&state.url("/login")).into_response();
    }
    let Some(language) = query.lang.filter(|lang| lang == "tr" || lang == "en") else {
        let detected = detect_browser_language(&headers);
        return Redirect::to(&state.url(&format!("/install?lang={detected}"))).into_response();
    };
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(InstallerTemplate {
        ui: UiText::new(&language),
        base_path: state.base_path.clone(),
        language,
        csrf_token: csrf_token.clone(),
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
}

pub(crate) async fn install_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AdminSetupForm>,
) -> Response {
    if state.db.has_admin().unwrap_or(true) {
        return StatusCode::NOT_FOUND.into_response();
    }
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
    let fallback_logo_url = form.forum_logo_url.trim();
    if form.language != "en" && form.language != "tr" {
        return (
            StatusCode::BAD_REQUEST,
            install_ui.error_language_unsupported,
        )
            .into_response();
    }
    if !is_valid_username(username) {
        return (StatusCode::BAD_REQUEST, install_ui.error_username_invalid).into_response();
    }
    if !valid_email(email) {
        return (StatusCode::BAD_REQUEST, install_ui.error_email_invalid).into_response();
    }
    if !password_meets_policy(&form.password, &[username, email])
        || form.password != form.password_confirm
    {
        return (StatusCode::BAD_REQUEST, install_ui.error_password_invalid).into_response();
    }
    if forum_name.len() < 2
        || forum_name.len() > 60
        || (uploaded_logo.is_none()
            && (fallback_logo_url.len() > 500
                || !(fallback_logo_url.is_empty()
                    || fallback_logo_url.starts_with("/static/")
                    || fallback_logo_url.starts_with("https://"))
                || fallback_logo_url.chars().any(char::is_control)))
    {
        return (
            StatusCode::BAD_REQUEST,
            install_ui.error_forum_identity_invalid,
        )
            .into_response();
    }
    let resolved_logo = if let Some(data_url) = uploaded_logo {
        if state.db.has_admin().unwrap_or(true) {
            return StatusCode::NOT_FOUND.into_response();
        }
        match save_uploaded_logo(&state.uploads_dir, data_url) {
            Ok(path) => path,
            Err(_) => {
                return (StatusCode::BAD_REQUEST, install_ui.logo_upload_too_large).into_response();
            }
        }
    } else {
        fallback_logo_url.to_string()
    };
    let logo_url = resolved_logo.as_str();
    match state.db.create_first_admin(username, email, &form.password) {
        Ok(true) => match state
            .db
            .save_forum_settings(forum_name, logo_url)
            .and_then(|_| state.db.save_forum_language(&form.language))
            .and_then(|_| state.db.login_user(username, &form.password))
        {
            Ok(Some(token)) => {
                let res = clear_pre_auth_csrf_cookie(
                    Redirect::to(&state.url("/admin")).into_response(),
                    state.cookie_path(),
                );
                session_cookie_response(res, &token, state.cookie_path())
            }
            _ => clear_pre_auth_csrf_cookie(
                Redirect::to(&state.url("/admin/login")).into_response(),
                state.cookie_path(),
            ),
        },
        Ok(false) => clear_pre_auth_csrf_cookie(
            Redirect::to(&state.url("/admin/login")).into_response(),
            state.cookie_path(),
        ),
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

#[cfg(test)]
mod tests {
    use super::detect_browser_language;
    use axum::http::{header::ACCEPT_LANGUAGE, HeaderMap, HeaderValue};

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
}
