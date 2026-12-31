use crate::{
    db::ProfileUpdate,
    i18n::UiText,
    mail::{render_template, resolve_public_base_url, send_email, TemplateVars},
    security::{
        client_ip, password_meets_policy, rate_limited_response, remove_uploaded_avatar,
        save_uploaded_avatar,
    },
    web::{auth::valid_email, context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};

pub(crate) async fn export_account_data(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    match state.db.export_user_data_for(ctx.user_id, ctx.actor()) {
        Ok(data) => {
            let filename: String = ctx
                .username
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(40)
                .collect();
            let mut response = axum::Json(data).into_response();
            response.headers_mut().insert(
                "content-disposition",
                format!("attachment; filename=\"neoforum-{filename}-data.json\"")
                    .parse()
                    .unwrap(),
            );
            response
        }
        Err(err) => db_error_response(&state, err, "export_user_data"),
    }
}

pub(crate) async fn delete_account_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AccountDeleteForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
        &format!("{ip}:acct_delete:{}", ctx.user_id),
        "account_security",
        5,
        Duration::from_secs(900),
    ) {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let db = state.db.clone();
    let user_id = ctx.user_id;
    let current_password = form.current_password;
    let deletion =
        tokio::task::spawn_blocking(move || db.delete_user_account(user_id, &current_password))
            .await;
    match deletion {
        Ok(Ok(crate::db::AccountDeletionResult::Deleted)) => {
            remove_uploaded_avatar(&state.uploads_dir, ctx.user_id);
            clear_session_cookie(
                Redirect::to(&state.url("/login")).into_response(),
                state.cookie_path(),
            )
        }
        Ok(Ok(crate::db::AccountDeletionResult::InvalidPassword)) => {
            Redirect::to(&state.url("/account/security?err=wrong_password")).into_response()
        }
        Ok(Ok(crate::db::AccountDeletionResult::LastAdmin)) => {
            Redirect::to(&state.url("/account/security?err=last_admin")).into_response()
        }
        Ok(Err(err)) => db_error_response(&state, err, "delete_user_account"),
        Err(err) => {
            tracing::error!(?err, "delete_user_account task panicked");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response()
        }
    }
}

pub(crate) async fn notifications_page(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let Some(user_id) = chrome.session.user_id else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let notifications = match state.db.list_notifications(user_id, chrome.session.actor()) {
        Ok(rows) => rows,
        Err(err) => return db_error_response(&state, err, "list_notifications"),
    };
    render_html(NotificationsTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        active_tab: "notifications".into(),
        notifications,
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn mark_notifications_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.mark_notifications_read(ctx.user_id) {
        Ok(()) => Redirect::to(&state.url("/notifications")).into_response(),
        Err(err) => db_error_response(&state, err, "mark_notifications_read"),
    }
}

pub(crate) async fn mark_forums_read_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.mark_forums_read(ctx.user_id) {
        Ok(()) => Redirect::to(&state.url("/")).into_response(),
        Err(err) => db_error_response(&state, err, "mark_forums_read"),
    }
}

pub(crate) async fn open_notification(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    match state.db.open_notification(ctx.user_id, id) {
        Ok(Some(post_id)) => Redirect::to(&state.url(&format!("/posts/{post_id}"))).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "open_notification"),
    }
}

pub(crate) async fn mark_notification_read_action(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.mark_notification_read(ctx.user_id, id) {
        Ok(Some(_)) => Redirect::to(&state.url("/notifications")).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "mark_notification_read"),
    }
}

pub(crate) async fn unread_notification_count(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return axum::body::Body::empty().into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return axum::body::Body::empty().into_response();
    };
    match state.db.unread_notification_count(ctx.user_id, ctx.actor()) {
        Ok(count) if count > 0 => {
            axum::response::Html(format!("<span class=\"notification-count\">{count}</span>"))
                .into_response()
        }
        Ok(_) => axum::body::Body::empty().into_response(),
        Err(err) => db_error_response(&state, err, "unread_notification_count"),
    }
}
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

fn account_notice_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("profile_saved") => ui.account_notice_profile_saved.clone(),
        Some("email_saved") => ui.account_notice_email_saved.clone(),
        Some("password_saved") => ui.account_notice_password_saved.clone(),
        Some("other_sessions_revoked") => ui.account_notice_sessions_revoked.clone(),
        Some("verification_sent") => ui.account_notice_verification_sent.clone(),
        Some("email_verified") => ui.account_notice_email_verified.clone(),
        Some("registration_created") => ui.account_notice_registration_created.clone(),
        Some("registration_verification_sent") => {
            ui.account_notice_registration_verification_sent.clone()
        }
        Some("pending_approval") => ui.notice_pending_approval.clone(),
        _ => String::new(),
    }
}

fn account_error_text(ui: &UiText, code: Option<&str>) -> String {
    match code {
        Some("avatar_invalid") => ui.account_err_avatar_invalid.clone(),
        Some("website_invalid") => ui.account_err_website_invalid.clone(),
        Some("username_invalid") => ui.account_err_username_invalid.clone(),
        Some("email_invalid") => ui.error_email_invalid.clone(),
        Some("email_taken") => ui.error_user_exists.clone(),
        Some("wrong_password") => ui.account_err_wrong_password.clone(),
        Some("last_admin") => ui.account_err_last_admin.clone(),
        Some("password_invalid") => ui.error_password_invalid.clone(),
        Some("mail_disabled") => ui.mail_err_disabled.clone(),
        Some("mail_failed") => ui.mail_err_send_failed.clone(),
        Some("registration_verification_failed") => {
            ui.account_err_registration_verification_failed.clone()
        }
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
        return Redirect::to(&state.url("/login")).into_response();
    };
    let profile = match state.db.get_account_profile(user_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Redirect::to(&state.url("/login")).into_response(),
        Err(err) => return db_error_response(&state, err, "account_profile"),
    };
    let mut profile = profile;
    if profile.avatar_url.starts_with('/') {
        profile.avatar_url = state.url(&profile.avatar_url);
    }
    let verification_notice = matches!(
        query.notice.as_deref(),
        Some("verification_sent" | "registration_verification_sent")
    );
    let notice_text = if profile.email_verified && verification_notice {
        String::new()
    } else {
        account_notice_text(&chrome.ui, query.notice.as_deref())
    };
    let error_text = account_error_text(&chrome.ui, query.err.as_deref());
    render_html(AccountProfileTemplate {
        ui: chrome.ui,
        base_path: state.base_path.clone(),
        active_tab: "account".into(),
        profile,
        notice_text,
        error_text,
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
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
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
        return Redirect::to(&state.url("/account?err=website_invalid")).into_response();
    }
    match state.db.update_username(ctx.user_id, &form.username) {
        Ok(true) => {}
        Ok(false) => {
            return Redirect::to(&state.url("/account?err=username_invalid")).into_response()
        }
        Err(err) => return db_error_response(&state, err, "update_username"),
    }
    let clear_avatar = form.remove_avatar.as_deref() == Some("1");
    let uploaded_avatar = if clear_avatar {
        remove_uploaded_avatar(&state.uploads_dir, ctx.user_id);
        None
    } else if let Some(data_url) = form
        .avatar_upload_data
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match save_uploaded_avatar(&state.uploads_dir, ctx.user_id, data_url) {
            Ok(path) => Some(path),
            Err(_) => {
                return Redirect::to(&state.url("/account?err=avatar_invalid")).into_response()
            }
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
        Ok(()) => {
            if form.email_followed_replies_present.is_some() {
                let enabled = form.email_followed_replies.as_deref() == Some("1");
                if let Err(err) = state
                    .db
                    .set_user_email_followed_replies(ctx.user_id, enabled)
                {
                    return db_error_response(&state, err, "set_user_email_followed_replies");
                }
            }
            Redirect::to(&state.url("/account?notice=profile_saved")).into_response()
        }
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
        return Redirect::to(&state.url("/login")).into_response();
    };
    let profile = match state.db.get_account_profile(user_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Redirect::to(&state.url("/login")).into_response(),
        Err(err) => return db_error_response(&state, err, "account_security"),
    };
    let mut profile = profile;
    if profile.avatar_url.starts_with('/') {
        profile.avatar_url = state.url(&profile.avatar_url);
    }
    let verification_notice = matches!(
        query.notice.as_deref(),
        Some("verification_sent" | "registration_verification_sent")
    );
    let notice_text = if profile.email_verified && verification_notice {
        String::new()
    } else {
        account_notice_text(&chrome.ui, query.notice.as_deref())
    };
    let error_text = account_error_text(&chrome.ui, query.err.as_deref());
    let mail_enabled = state.db.mail_settings().is_enabled();
    render_html(AccountSecurityTemplate {
        ui: chrome.ui,
        base_path: state.base_path.clone(),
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
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn update_account_email_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AccountEmailForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
        &format!("{ip}:acct_email:{}", ctx.user_id),
        "account_security",
        5,
        Duration::from_secs(900),
    ) {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let email = form.email.trim().to_string();
    if !valid_email(&email) {
        return Redirect::to(&state.url("/account/security?err=email_invalid")).into_response();
    }
    let db = state.db.clone();
    let user_id = ctx.user_id;
    let current_password = form.current_password;
    let email_for_db = email.clone();
    let update_res = tokio::task::spawn_blocking(move || {
        db.update_user_email(user_id, &current_password, &email_for_db)
    })
    .await;
    match update_res {
        Ok(Ok(Ok(()))) => {
            let mail_cfg = state.db.mail_settings();
            if mail_cfg.is_enabled() {
                if let Ok(raw_tok) = state
                    .db
                    .create_auth_token(ctx.user_id, "email_verify", 1440)
                {
                    let base_url = resolve_public_base_url(
                        &mail_cfg.site_base_url,
                        &headers,
                        &state.base_path,
                    );
                    let action_url = format!("{base_url}/verify-email#{raw_tok}");
                    let (forum_name, _) = branded(&state);
                    let db_clone = state.db.clone();
                    let uname = ctx.username.clone();
                    let target_email = email;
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
            Redirect::to(&state.url("/account/security?notice=email_saved")).into_response()
        }
        Ok(Ok(Err("wrong_password"))) => {
            Redirect::to(&state.url("/account/security?err=wrong_password")).into_response()
        }
        Ok(Ok(Err("email_taken"))) => {
            Redirect::to(&state.url("/account/security?err=email_taken")).into_response()
        }
        Ok(Ok(Err(_))) => {
            Redirect::to(&state.url("/account/security?err=email_invalid")).into_response()
        }
        Ok(Err(err)) => db_error_response(&state, err, "update_user_email"),
        Err(err) => {
            tracing::error!(?err, "update_user_email task panicked");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response()
        }
    }
}

pub(crate) async fn resend_verification_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
        return Redirect::to(&state.url("/account/security?err=mail_disabled")).into_response();
    }
    let Some((username, email, verified)) =
        state.db.user_email_and_name(ctx.user_id).ok().flatten()
    else {
        return Redirect::to(&state.url("/account/security")).into_response();
    };
    if verified || email.trim().is_empty() {
        return Redirect::to(&state.url("/account/security?notice=email_verified")).into_response();
    }
    let raw_tok = match state
        .db
        .create_auth_token(ctx.user_id, "email_verify", 1440)
    {
        Ok(t) => t,
        Err(err) => return db_error_response(&state, err, "create_email_verify_token"),
    };
    let base_url = resolve_public_base_url(&mail_cfg.site_base_url, &headers, &state.base_path);
    let action_url = format!("{base_url}/verify-email#{raw_tok}");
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
            Redirect::to(&state.url("/account/security?notice=verification_sent")).into_response()
        }
        Err(err) => {
            state.db.record_mail_log(
                "email_verification",
                &email,
                &mail_cfg.provider,
                "failed",
                &err,
            );
            Redirect::to(&state.url("/account/security?err=mail_failed")).into_response()
        }
    }
}

pub(crate) async fn change_account_password_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AccountPasswordForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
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
        &format!("{ip}:acct_pw:{}", ctx.user_id),
        "account_security",
        10,
        Duration::from_secs(900),
    ) {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !password_meets_policy(&form.new_password, &[ctx.username.as_str()])
        || form.new_password != form.confirm_password
    {
        return Redirect::to(&state.url("/account/security?err=password_invalid")).into_response();
    }
    let db = state.db.clone();
    let user_id = ctx.user_id;
    let current_password = form.current_password;
    let new_password = form.new_password;
    let pw_res = tokio::task::spawn_blocking(move || {
        db.change_user_password(user_id, &token, &current_password, &new_password)
    })
    .await;
    match pw_res {
        Ok(Ok(Ok(()))) => {
            Redirect::to(&state.url("/account/security?notice=password_saved")).into_response()
        }
        Ok(Ok(Err("wrong_password"))) => {
            Redirect::to(&state.url("/account/security?err=wrong_password")).into_response()
        }
        Ok(Ok(Err(_))) => {
            Redirect::to(&state.url("/account/security?err=password_invalid")).into_response()
        }
        Ok(Err(err)) => db_error_response(&state, err, "change_user_password"),
        Err(err) => {
            tracing::error!(?err, "change_user_password task panicked");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response()
        }
    }
}

pub(crate) async fn revoke_other_sessions_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.revoke_other_user_sessions(ctx.user_id, &token) {
        Ok(_) => Redirect::to(&state.url("/account/security?notice=other_sessions_revoked"))
            .into_response(),
        Err(err) => db_error_response(&state, err, "revoke_other_user_sessions"),
    }
}

fn parse_unsub_form_body(body: &str) -> (Option<String>, Option<i64>, Option<String>) {
    let mut token = None;
    let mut thread = None;
    let mut scope = None;
    for pair in body.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match k.trim() {
            "token" => token = Some(v.to_string()),
            "thread" => thread = v.parse::<i64>().ok().filter(|&id| id > 0),
            "scope" => scope = Some(v.to_string()),
            _ => {}
        }
    }
    (token, thread, scope)
}

pub(crate) async fn email_unsubscribe_page(
    State(state): State<AppState>,
    Query(query): Query<EmailUnsubscribeQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let token = query.token.unwrap_or_default().trim().to_string();
    let thread_id = query.thread.filter(|&id| id > 0);
    let (valid, thread_title) = match state.db.lookup_unsub_token_info(&token, thread_id) {
        Ok(Some((_username, maybe_title))) => (true, maybe_title.unwrap_or_default()),
        Ok(None) => (false, String::new()),
        Err(err) => return db_error_response(&state, err, "lookup_unsub_token_info"),
    };
    render_html(EmailUnsubscribeTemplate {
        ui: chrome.ui,
        base_path: state.base_path.clone(),
        active_tab: String::new(),
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
        valid,
        completed: false,
        token,
        thread_id: thread_id.unwrap_or(0),
        thread_title,
        status_message: String::new(),
    })
}

pub(crate) async fn email_unsubscribe_action(
    State(state): State<AppState>,
    Query(query): Query<EmailUnsubscribeQuery>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let (body_token, body_thread, body_scope) = parse_unsub_form_body(&body);
    let token = body_token
        .or(query.token)
        .unwrap_or_default()
        .trim()
        .to_string();
    let target_thread = match body_scope.as_deref() {
        Some("all") => None,
        _ => body_thread.or(query.thread).filter(|&id| id > 0),
    };
    let (valid, completed, status_message) =
        match state.db.unsubscribe_by_token(&token, target_thread) {
            Ok(Some((_username, true))) => (true, true, chrome.ui.email_unsub_done_thread.clone()),
            Ok(Some((_username, false))) => (true, true, chrome.ui.email_unsub_done_all.clone()),
            Ok(None) => (false, false, String::new()),
            Err(err) => return db_error_response(&state, err, "unsubscribe_by_token"),
        };
    render_html(EmailUnsubscribeTemplate {
        ui: chrome.ui,
        base_path: state.base_path.clone(),
        active_tab: String::new(),
        stats: default_stats(&state.db),
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
        valid,
        completed,
        token: String::new(),
        thread_id: 0,
        thread_title: String::new(),
        status_message,
    })
}
