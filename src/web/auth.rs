use crate::{
    mail::{render_template, resolve_public_base_url, send_email, TemplateVars},
    security::{
        attach_pre_auth_csrf_cookie, clear_pre_auth_csrf_cookie, client_ip, is_valid_username,
        password_meets_policy, pre_auth_csrf_token, rate_limited_response, verify_pre_auth_csrf,
    },
    web::{context::*, forms::*, templates::*},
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

pub(crate) async fn admin_login_page(
    State(state): State<AppState>,
    Query(query): Query<AuthPageQuery>,
    headers: HeaderMap,
) -> Response {
    if !state.db.has_admin().unwrap_or(false) {
        return Redirect::to(&state.url("/install")).into_response();
    }
    let chrome = load_page_chrome(&state, &headers);
    // Already signed in: the login form is pointless (and confusing after the
    // session was created in another tab), so bounce back to the forum.
    if chrome.session.user_id.is_some() {
        return Redirect::to(&state.url("/")).into_response();
    }
    let mut ui = chrome.ui.clone();
    set_session_email_verification_banner(&state, &headers, &mut ui);
    let notice_text = match query.notice.as_deref() {
        Some("password_reset") => ui.reset_pw_notice_done.clone(),
        Some("email_verified") => ui.account_notice_email_verified.clone(),
        _ => String::new(),
    };
    let error_text = match query.err.as_deref() {
        Some("invalid_token") => ui.reset_pw_err_invalid.clone(),
        Some("credentials") => ui.error_credentials.clone(),
        _ => String::new(),
    };
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(AdminAccessTemplate {
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        ui,
        base_path: chrome.base_path,
        mode: "login".into(),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        csrf_token: csrf_token.clone(),
        active_tab: "login".into(),
        notice_text,
        error_text,
        turnstile_enabled: false,
        turnstile_site_key: String::new(),
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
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
        return Redirect::to(&state.url("/login?err=credentials")).into_response();
    }
    let remember_me = matches!(
        form.remember_me.as_deref(),
        Some("1") | Some("on") | Some("true")
    );
    let login_res = {
        let db = state.db.clone();
        let login = form.login.clone();
        let password = form.password.clone();
        tokio::task::spawn_blocking(move || {
            db.login_user_with_persistence(&login, &password, remember_me)
        })
        .await
        .unwrap_or_else(|_| Err(rusqlite::Error::InvalidQuery))
    };
    match login_res {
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
            let res = clear_pre_auth_csrf_cookie(
                Redirect::to(&state.url(target)).into_response(),
                state.cookie_path(),
            );
            session_cookie_response_with_persistence(res, &token, state.cookie_path(), remember_me)
        }
        Ok(None) => Redirect::to(&state.url("/login?err=credentials")).into_response(),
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

pub(crate) async fn register_page(
    State(state): State<AppState>,
    Query(query): Query<AuthPageQuery>,
    headers: HeaderMap,
) -> Response {
    if !state.db.registration_open() {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_registration_closed,
        )
            .into_response();
    }
    let chrome = load_page_chrome(&state, &headers);
    // Already signed in: skip the registration form.
    if chrome.session.user_id.is_some() {
        return Redirect::to(&state.url("/")).into_response();
    }
    let mut ui = chrome.ui.clone();
    set_session_email_verification_banner(&state, &headers, &mut ui);
    let turnstile = state
        .db
        .forum_extended_settings()
        .turnstile
        .with_env_fallback();
    let turnstile_enabled = turnstile.is_enabled();
    let error_text = match query.err.as_deref() {
        Some("turnstile") => ui.auth_turnstile_error.clone(),
        Some("spam_blocked") => ui.auth_spam_blocked_error.clone(),
        _ => String::new(),
    };
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(AdminAccessTemplate {
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        ui,
        base_path: chrome.base_path,
        mode: "register".into(),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        csrf_token: csrf_token.clone(),
        active_tab: "register".into(),
        notice_text: String::new(),
        error_text,
        turnstile_enabled,
        turnstile_site_key: if turnstile_enabled {
            turnstile.site_key
        } else {
            String::new()
        },
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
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
    if !is_valid_username(username) {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_username_invalid,
        )
            .into_response();
    }
    if !valid_email(email) {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_email_invalid).into_response();
    }
    if !password_meets_policy(&form.password, &[username, email])
        || form.password != form.password_confirm
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_password_invalid,
        )
            .into_response();
    }
    let extended = state.db.forum_extended_settings();
    let turnstile = extended.turnstile.with_env_fallback();
    if !verify_registration_turnstile(
        &turnstile,
        form.turnstile_token.as_deref().unwrap_or_default(),
        Some(&ip),
        TURNSTILE_SITEVERIFY_URL,
    )
    .await
    {
        return Redirect::to(&state.url("/register?err=turnstile")).into_response();
    }
    if check_stopforumspam(
        extended.stopforumspam_enabled,
        email,
        &ip,
        username,
        STOPFORUMSPAM_API_URL,
    )
    .await
    {
        return Redirect::to(&state.url("/register?err=spam_blocked")).into_response();
    }
    let register_res = {
        let db = state.db.clone();
        let username_owned = username.to_string();
        let email_owned = email.to_string();
        let password_owned = form.password.clone();
        tokio::task::spawn_blocking(move || {
            db.register_user(&username_owned, &email_owned, &password_owned)
        })
        .await
        .unwrap_or_else(|_| Err(rusqlite::Error::InvalidQuery))
    };
    match register_res {
        Ok(new_user_id) => {
            if let Some(old_token) = session_token(&headers) {
                let _ = state.db.logout_user(&old_token);
            }
            let mail_cfg = state.db.mail_settings();
            let registration_notice = if mail_cfg.is_enabled() {
                let base_url =
                    resolve_public_base_url(&mail_cfg.site_base_url, &headers, &state.base_path);
                let (forum_name, _) = branded(&state);
                let verify_result =
                    match state
                        .db
                        .create_auth_token(new_user_id, "email_verify", 1440)
                    {
                        Ok(raw_tok) => {
                            let action_url = format!("{base_url}/verify-email#{raw_tok}");
                            match state.db.get_email_template("email_verification") {
                                Ok(tpl) => {
                                    let rendered = render_template(
                                        &tpl,
                                        &TemplateVars {
                                            forum_name: &forum_name,
                                            site_url: &base_url,
                                            username,
                                            email,
                                            action_url: &action_url,
                                            expires_minutes: 1440,
                                        },
                                    );
                                    send_email(&mail_cfg, email, &rendered).await
                                }
                                Err(err) => Err(format!(
                                    "Could not load verification email template: {err}"
                                )),
                            }
                        }
                        Err(err) => {
                            Err(format!("Could not create email verification token: {err}"))
                        }
                    };
                match verify_result {
                    Ok(()) => {
                        state.db.record_mail_log(
                            "email_verification",
                            email,
                            &mail_cfg.provider,
                            "sent",
                            "",
                        );
                        "registration_verification_sent"
                    }
                    Err(err) => {
                        tracing::error!(%err, "failed to send registration verification email");
                        state.db.record_mail_log(
                            "email_verification",
                            email,
                            &mail_cfg.provider,
                            "failed",
                            &err,
                        );
                        "registration_verification_failed"
                    }
                }
            } else {
                "registration_created"
            };

            if mail_cfg.is_enabled() && mail_cfg.send_welcome_email {
                let db_clone = state.db.clone();
                let base_url =
                    resolve_public_base_url(&mail_cfg.site_base_url, &headers, &state.base_path);
                let (forum_name, _) = branded(&state);
                let uname = username.to_string();
                let target_email = email.to_string();
                tokio::spawn(async move {
                    if let Ok(tpl) = db_clone.get_email_template("welcome") {
                        let rendered = render_template(
                            &tpl,
                            &TemplateVars {
                                forum_name: &forum_name,
                                site_url: &base_url,
                                username: &uname,
                                email: &target_email,
                                action_url: &base_url,
                                expires_minutes: 0,
                            },
                        );
                        match send_email(&mail_cfg, &target_email, &rendered).await {
                            Ok(()) => db_clone.record_mail_log(
                                "welcome",
                                &target_email,
                                &mail_cfg.provider,
                                "sent",
                                "",
                            ),
                            Err(err) => db_clone.record_mail_log(
                                "welcome",
                                &target_email,
                                &mail_cfg.provider,
                                "failed",
                                &err,
                            ),
                        }
                    }
                });
            }
            match state.db.login_user(username, &form.password) {
                Ok(Some(token)) => {
                    let res = clear_pre_auth_csrf_cookie(
                        Redirect::to(
                            &state.url(&format!("/account/security?notice={registration_notice}")),
                        )
                        .into_response(),
                        state.cookie_path(),
                    );
                    session_cookie_response(res, &token, state.cookie_path())
                }
                _ => clear_pre_auth_csrf_cookie(
                    Redirect::to(&state.url("/login")).into_response(),
                    state.cookie_path(),
                ),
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

const TURNSTILE_SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[derive(serde::Deserialize)]
struct TurnstileSiteverifyResponse {
    success: bool,
}

async fn verify_registration_turnstile(
    settings: &crate::models::TurnstileSettings,
    token: &str,
    remote_ip: Option<&str>,
    endpoint: &str,
) -> bool {
    registration_turnstile_check(settings, || async move {
        if token.trim().is_empty() || token.len() > 2048 {
            return false;
        }
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
        else {
            return false;
        };
        let mut fields = vec![
            ("secret", settings.secret_key.as_str()),
            ("response", token),
        ];
        if let Some(remote_ip) = remote_ip {
            fields.push(("remoteip", remote_ip));
        }
        let response = match client.post(endpoint).form(&fields).send().await {
            Ok(response) if response.status().is_success() => response,
            _ => return false,
        };
        response
            .text()
            .await
            .is_ok_and(|body| parse_turnstile_siteverify(true, &body))
    })
    .await
}

async fn registration_turnstile_check<F, Fut>(
    settings: &crate::models::TurnstileSettings,
    verify: F,
) -> bool
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    if !settings.is_enabled() {
        return true;
    }
    verify().await
}

fn parse_turnstile_siteverify(status_success: bool, response_body: &str) -> bool {
    status_success
        && serde_json::from_str::<TurnstileSiteverifyResponse>(response_body)
            .is_ok_and(|result| result.success)
}

const STOPFORUMSPAM_API_URL: &str = "https://api.stopforumspam.org/api";

#[derive(serde::Deserialize)]
struct StopForumSpamField {
    appears: u8,
    #[serde(default)]
    confidence: f64,
}

#[derive(serde::Deserialize)]
struct StopForumSpamResponse {
    success: u8,
    email: Option<StopForumSpamField>,
    ip: Option<StopForumSpamField>,
    username: Option<StopForumSpamField>,
}

fn parse_stopforumspam_response(response_body: &str) -> bool {
    let Ok(parsed) = serde_json::from_str::<StopForumSpamResponse>(response_body) else {
        return false;
    };
    if parsed.success != 1 {
        return false;
    }
    let email_bad = parsed.email.is_some_and(|f| f.appears == 1);
    let ip_bad = parsed
        .ip
        .is_some_and(|f| f.appears == 1 && f.confidence >= 50.0);
    let user_bad = parsed
        .username
        .is_some_and(|f| f.appears == 1 && f.confidence >= 90.0);
    email_bad || ip_bad || user_bad
}

async fn check_stopforumspam(
    enabled: bool,
    email: &str,
    ip: &str,
    username: &str,
    endpoint: &str,
) -> bool {
    if !enabled {
        return false;
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
    else {
        return false;
    };
    let res = client
        .get(endpoint)
        .query(&[
            ("email", email),
            ("ip", ip),
            ("username", username),
            ("json", ""),
        ])
        .send()
        .await;
    let Ok(response) = res else {
        tracing::warn!("stopforumspam lookup failed; failing open");
        return false;
    };
    if !response.status().is_success() {
        return false;
    }
    response
        .text()
        .await
        .is_ok_and(|body| parse_stopforumspam_response(&body))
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
    clear_session_cookie(
        Redirect::to(&state.url("/")).into_response(),
        state.cookie_path(),
    )
}

pub(crate) async fn forgot_password_page(
    State(state): State<AppState>,
    Query(query): Query<AuthPageQuery>,
    headers: HeaderMap,
) -> Response {
    let chrome = load_page_chrome(&state, &headers);
    let mut ui = chrome.ui.clone();
    set_session_email_verification_banner(&state, &headers, &mut ui);
    let mail_enabled = state.db.mail_settings().is_enabled();
    let sent = query.notice.as_deref() == Some("sent");
    let error_text = match query.err.as_deref() {
        Some("email_invalid") => ui.error_email_invalid.clone(),
        _ => String::new(),
    };
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(ForgotPasswordTemplate {
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        ui,
        base_path: chrome.base_path,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        csrf_token: csrf_token.clone(),
        active_tab: "forgot-password".into(),
        mail_enabled,
        sent,
        error_text,
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
}

pub(crate) async fn forgot_password_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<ForgotPasswordForm>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "forgot_pw", 5, Duration::from_secs(900))
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let email = form.email.trim();
    if !valid_email(email) {
        return Redirect::to(&state.url("/forgot-password?err=email_invalid")).into_response();
    }
    let mail_cfg = state.db.mail_settings();
    if !mail_cfg.is_enabled() {
        return Redirect::to(&state.url("/forgot-password")).into_response();
    }
    // Always return the exact same confirmation to prevent account enumeration
    if let Ok(Some((user_id, username, target_email, is_banned))) =
        state.db.find_user_for_password_reset(email)
    {
        if !is_banned {
            if let Ok(raw_tok) = state.db.create_auth_token(user_id, "password_reset", 30) {
                let base_url =
                    resolve_public_base_url(&mail_cfg.site_base_url, &headers, &state.base_path);
                let action_url = format!("{base_url}/reset-password#{raw_tok}");
                let (forum_name, _) = branded(&state);
                let db_clone = state.db.clone();
                tokio::spawn(async move {
                    if let Ok(tpl) = db_clone.get_email_template("password_reset") {
                        let rendered = render_template(
                            &tpl,
                            &TemplateVars {
                                forum_name: &forum_name,
                                site_url: &base_url,
                                username: &username,
                                email: &target_email,
                                action_url: &action_url,
                                expires_minutes: 30,
                            },
                        );
                        match send_email(&mail_cfg, &target_email, &rendered).await {
                            Ok(()) => db_clone.record_mail_log(
                                "password_reset",
                                &target_email,
                                &mail_cfg.provider,
                                "sent",
                                "",
                            ),
                            Err(err) => db_clone.record_mail_log(
                                "password_reset",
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
    }
    Redirect::to(&state.url("/forgot-password?notice=sent")).into_response()
}

pub(crate) async fn reset_password_page(
    State(state): State<AppState>,
    Query(query): Query<AuthPageQuery>,
    headers: HeaderMap,
) -> Response {
    let show_form = query.err.as_deref() != Some("invalid_token");
    reset_password_response(&state, &headers, "", query.err.as_deref(), show_form)
}

fn reset_password_response(
    state: &AppState,
    headers: &HeaderMap,
    token: &str,
    error: Option<&str>,
    show_form: bool,
) -> Response {
    let chrome = load_page_chrome(state, headers);
    let mut ui = chrome.ui.clone();
    set_session_email_verification_banner(state, headers, &mut ui);
    let peek = if token.is_empty() {
        None
    } else {
        state
            .db
            .peek_valid_auth_token(token, "password_reset")
            .ok()
            .flatten()
    };
    let resolved_form = show_form && (token.is_empty() || peek.is_some());
    let target_username = peek.map(|(_, username, _)| username).unwrap_or_default();
    let error_text = match error {
        Some("password_invalid") => ui.error_password_invalid.clone(),
        _ => String::new(),
    };
    let csrf_token = pre_auth_csrf_token(headers);
    let response = render_html(ResetPasswordTemplate {
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        ui,
        base_path: chrome.base_path,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        csrf_token: csrf_token.clone(),
        active_tab: "reset-password".into(),
        token: token.to_string(),
        token_valid: resolved_form,
        target_username,
        error_text,
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
}

pub(crate) async fn reset_password_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<ResetPasswordForm>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "reset_pw", 10, Duration::from_secs(900))
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    if !valid_auth_link_token(&form.token) {
        return reset_password_response(&state, &headers, "", Some("invalid_token"), false);
    }
    let target_username = match state
        .db
        .peek_valid_auth_token(&form.token, "password_reset")
    {
        Ok(Some((_, username, _))) => username,
        Ok(None) => {
            return reset_password_response(&state, &headers, "", Some("invalid_token"), false)
        }
        Err(err) => return db_error_response(&state, err, "peek_password_reset_token"),
    };
    if !password_meets_policy(&form.new_password, &[target_username.as_str()])
        || form.new_password != form.confirm_password
    {
        return reset_password_response(
            &state,
            &headers,
            &form.token,
            Some("password_invalid"),
            true,
        );
    }
    let reset_res = {
        let db = state.db.clone();
        let token_owned = form.token.clone();
        let password_owned = form.new_password.clone();
        tokio::task::spawn_blocking(move || {
            db.consume_password_reset_token(&token_owned, &password_owned)
        })
        .await
        .unwrap_or_else(|_| Err(rusqlite::Error::InvalidQuery))
    };
    match reset_res {
        Ok(Some(_)) => clear_pre_auth_csrf_cookie(
            Redirect::to(&state.url("/login?notice=password_reset")).into_response(),
            state.cookie_path(),
        ),
        Ok(None) => Redirect::to(&state.url("/login?err=invalid_token")).into_response(),
        Err(err) => db_error_response(&state, err, "consume_password_reset_token"),
    }
}

pub(crate) async fn verify_email_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let chrome = load_page_chrome(&state, &headers);
    let csrf_token = pre_auth_csrf_token(&headers);
    let response = render_html(VerifyEmailTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: csrf_token.clone(),
        active_tab: "account".into(),
        awaiting_confirmation: true,
        verified: false,
        verified_username: String::new(),
        stats: default_stats(&state.db),
        render_us: 0,
    });
    attach_pre_auth_csrf_cookie(response, &csrf_token, state.cookie_path())
}

pub(crate) async fn verify_email_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<VerifyEmailForm>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "verify_email", 10, Duration::from_secs(900))
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !verify_pre_auth_csrf(&headers, &form.csrf_token) {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let (verified, verified_username) = if !valid_auth_link_token(&form.token) {
        (false, String::new())
    } else {
        match state.db.consume_email_verification_token(&form.token) {
            Ok(Some(username)) => (true, username),
            Ok(None) => (false, String::new()),
            Err(err) => return db_error_response(&state, err, "consume_email_verification_token"),
        }
    };
    let chrome = load_page_chrome(&state, &headers);
    let response = render_html(VerifyEmailTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: String::new(),
        active_tab: "account".into(),
        awaiting_confirmation: false,
        verified,
        verified_username,
        stats: default_stats(&state.db),
        render_us: 0,
    });
    if verified {
        clear_pre_auth_csrf_cookie(response, state.cookie_path())
    } else {
        response
    }
}

fn valid_auth_link_token(token: &str) -> bool {
    token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::{
        parse_turnstile_siteverify, registration_turnstile_check, valid_email, AdminAccessTemplate,
    };
    use crate::{
        i18n::UiText,
        models::{ForumStats, SubnavShortcut, TurnstileSettings},
    };
    use askama::Template;

    #[test]
    fn validates_basic_emails() {
        assert!(valid_email("admin@example.com"));
        assert!(!valid_email("not-an-email"));
        assert!(!valid_email("user@localhost"));
        assert!(!valid_email("bad email@example.com"));
    }

    #[tokio::test]
    async fn turnstile_is_skipped_when_optional_keys_are_not_both_configured() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let settings = TurnstileSettings {
            site_key: "public-site-key".into(),
            secret_key: String::new(),
        };
        let verifier_called = AtomicBool::new(false);
        let accepted = registration_turnstile_check(&settings, || async {
            verifier_called.store(true, Ordering::SeqCst);
            false
        })
        .await;
        assert!(accepted);
        assert!(!verifier_called.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn enabled_turnstile_requires_a_successful_siteverify_response() {
        let settings = TurnstileSettings {
            site_key: "public-site-key".into(),
            secret_key: "private-secret-key".into(),
        };
        assert!(registration_turnstile_check(&settings, || async { true }).await);
        assert!(!registration_turnstile_check(&settings, || async { false }).await);
        assert!(parse_turnstile_siteverify(true, r#"{"success":true}"#));
        assert!(!parse_turnstile_siteverify(true, r#"{"success":false}"#));
        assert!(!parse_turnstile_siteverify(false, r#"{"success":true}"#));
        assert!(!parse_turnstile_siteverify(true, "not-json"));
    }

    fn render_access(mode: &str, turnstile_enabled: bool) -> String {
        let mut ui = UiText::new("en");
        ui.site_nav_show_home = true;
        ui.category_subnav_links = vec![SubnavShortcut {
            id: 1,
            label: "Example category".into(),
            url: "/forums/example".into(),
        }];
        AdminAccessTemplate {
            ui,
            base_path: String::new(),
            mode: mode.into(),
            site_name: "Example Forum".into(),
            logo_url: String::new(),
            is_admin: false,
            account_name: "Sign in".into(),
            account_avatar_url: String::new(),
            csrf_token: "csrf-token".into(),
            active_tab: mode.into(),
            notice_text: String::new(),
            error_text: String::new(),
            turnstile_enabled,
            turnstile_site_key: if turnstile_enabled {
                "site-key".into()
            } else {
                String::new()
            },
            stats: ForumStats {
                total_threads: 0,
                total_posts: 0,
                total_users: 0,
                unanswered_threads: 0,
                site_tagline: String::new(),
                announcement_text: String::new(),
                announcement_style: "info".into(),
                analytics_ga_id: String::new(),
            },
            render_us: 0,
        }
        .render()
        .expect("render auth page")
    }

    #[test]
    fn auth_templates_render_integrated_forms_and_conditional_turnstile() {
        let login = render_access("login", true);
        assert!(login.contains("class=\"forum-auth-board\""));
        assert!(login.contains("Log in"));
        assert!(login.contains("Example category"));
        assert!(login.contains(">Home</a>"));
        assert!(login.contains("Stay logged in"));
        assert!(!login.contains("cf-turnstile"));
        assert!(!login.contains("Back to forum"));
        assert!(!login.contains("Passkey"));

        let register_enabled = render_access("register", true);
        assert!(register_enabled.contains("data-sitekey=\"site-key\""));
        assert!(register_enabled.contains("turnstile_token"));
        assert!(register_enabled.contains("https://challenges.cloudflare.com/turnstile/v0/api.js"));
        assert!(register_enabled.contains("Already registered?"));

        let register_disabled = render_access("register", false);
        assert!(!register_disabled.contains("cf-turnstile"));
        assert!(!register_disabled.contains("api.js"));
    }

    #[test]
    fn stopforumspam_parser_blocks_known_spammers_and_avoids_low_confidence_fps() {
        let bad_email = r#"{"success":1,"email":{"appears":1,"confidence":100},"ip":{"appears":0,"confidence":0},"username":{"appears":0,"confidence":0}}"#;
        assert!(super::parse_stopforumspam_response(bad_email));

        let bad_ip = r#"{"success":1,"email":{"appears":0},"ip":{"appears":1,"confidence":75.5},"username":{"appears":0}}"#;
        assert!(super::parse_stopforumspam_response(bad_ip));

        let shared_ip_low = r#"{"success":1,"email":{"appears":0},"ip":{"appears":1,"confidence":12.0},"username":{"appears":1,"confidence":25.0}}"#;
        assert!(!super::parse_stopforumspam_response(shared_ip_low));

        assert!(!super::parse_stopforumspam_response("invalid-json"));
    }
}
