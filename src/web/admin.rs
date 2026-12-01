use crate::{
    i18n::UiText,
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};

pub(crate) async fn admin_entry(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = session_token(&headers) else {
        let path = if state.db.has_admin().unwrap_or(false) {
            "/admin/login"
        } else {
            "/install"
        };
        return Redirect::to(path).into_response();
    };
    let Some((_, admin_name, is_admin, csrf_token)) =
        state.db.session_context(&token).ok().flatten()
    else {
        return Redirect::to("/login").into_response();
    };
    if !is_admin {
        return Redirect::to("/").into_response();
    }
    let (site_name, logo_url) = branded(&state);
    render_html(AdminTemplate {
        ui: ui_text(&state),
        active_tab: "admin".into(),
        stats: default_stats(&state.db),
        site_name,
        logo_url,
        account_name: admin_name.clone(),
        admin_name,
        csrf_token,
        is_admin: true,
        categories: state.db.list_categories().unwrap_or_default(),
        language: state.db.forum_language(),
        render_us: 0,
    })
}

pub(crate) async fn install_page(
    State(state): State<AppState>,
    Query(query): Query<InstallQuery>,
) -> Response {
    if state.db.has_admin().unwrap_or(false) {
        return Redirect::to("/login").into_response();
    }
    let site_name = branded(&state).0;
    let language = query
        .lang
        .filter(|lang| lang == "tr" || lang == "en")
        .unwrap_or_else(|| state.db.forum_language());
    render_html(InstallerTemplate {
        site_name,
        ui: UiText::new(&language),
        language,
    })
}

pub(crate) async fn install_action(
    State(state): State<AppState>,
    Form(form): Form<AdminSetupForm>,
) -> Response {
    let install_ui = UiText::new(&form.language);
    let username = form.username.trim();
    let email = form.email.trim();
    let forum_name = form.forum_name.trim();
    let logo_url = form.forum_logo_url.trim();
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
    if form.password.len() < 12 || form.password != form.password_confirm {
        return (StatusCode::BAD_REQUEST, install_ui.error_password_invalid).into_response();
    }
    if forum_name.len() < 2
        || forum_name.len() > 60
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
                session_cookie_response(Redirect::to("/admin").into_response(), &token)
            }
            _ => Redirect::to("/admin/login").into_response(),
        },
        Ok(false) => Redirect::to("/admin/login").into_response(),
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
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .session_context(&token)
        .ok()
        .flatten()
        .is_some_and(|(_, _, admin, _)| admin)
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
    let name = form.name.trim();
    let description = form.description.trim();
    if name.is_empty()
        || name.len() > 80
        || description.len() > 300
        || crate::markdown::slugify(name).is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_category_invalid,
        )
            .into_response();
    }
    match state.db.create_category(name, description) {
        Ok(_) => Redirect::to("/admin").into_response(),
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            (StatusCode::CONFLICT, ui_text(&state).error_category_exists).into_response()
        }
        Err(err) => {
            tracing::error!(?err, "failed to create category");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_category_create,
            )
                .into_response()
        }
    }
}

pub(crate) async fn admin_login_page(State(state): State<AppState>) -> Response {
    if !state.db.has_admin().unwrap_or(false) {
        return Redirect::to("/install").into_response();
    }
    let (site_name, logo_url) = branded(&state);
    render_html(AdminAccessTemplate {
        ui: ui_text(&state),
        mode: "login".into(),
        site_name,
        logo_url,
        is_admin: false,
        account_name: ui_text(&state).sign_in,
        csrf_token: String::new(),
        active_tab: "admin".into(),
        stats: default_stats(&state.db),
        render_us: 0,
    })
}

pub(crate) async fn admin_login_action(
    State(state): State<AppState>,
    Form(form): Form<AdminLoginForm>,
) -> Response {
    match state.db.login_user(&form.login, &form.password) {
        Ok(Some(token)) => {
            let target = if state
                .db
                .session_context(&token)
                .ok()
                .flatten()
                .is_some_and(|(_, _, admin, _)| admin)
            {
                "/admin"
            } else {
                "/"
            };
            session_cookie_response(Redirect::to(target).into_response(), &token)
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

pub(crate) async fn register_page(State(state): State<AppState>) -> Response {
    let (site_name, logo_url) = branded(&state);
    render_html(AdminAccessTemplate {
        ui: ui_text(&state),
        mode: "register".into(),
        site_name,
        logo_url,
        is_admin: false,
        account_name: ui_text(&state).sign_in,
        csrf_token: String::new(),
        active_tab: "register".into(),
        stats: default_stats(&state.db),
        render_us: 0,
    })
}

pub(crate) async fn register_action(
    State(state): State<AppState>,
    Form(form): Form<RegisterForm>,
) -> Response {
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
    if form.password.len() < 12 || form.password != form.password_confirm {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_password_invalid,
        )
            .into_response();
    }
    match state.db.register_user(username, email, &form.password) {
        Ok(_) => match state.db.login_user(username, &form.password) {
            Ok(Some(token)) => session_cookie_response(Redirect::to("/").into_response(), &token),
            _ => Redirect::to("/login").into_response(),
        },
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
    let Some(token) = session_token(&headers) else {
        return Redirect::to("/login").into_response();
    };
    if !state
        .db
        .session_context(&token)
        .ok()
        .flatten()
        .is_some_and(|(_, _, admin, _)| admin)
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
    let name = form.forum_name.trim();
    let logo = form.forum_logo_url.trim();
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
    match state
        .db
        .save_forum_settings(name, logo)
        .and_then(|_| state.db.save_forum_language(&form.language))
    {
        Ok(()) => Redirect::to("/admin").into_response(),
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
    use super::valid_email;

    #[test]
    fn validates_basic_emails() {
        assert!(valid_email("admin@example.com"));
        assert!(!valid_email("not-an-email"));
        assert!(!valid_email("user@localhost"));
        assert!(!valid_email("bad email@example.com"));
    }
}
