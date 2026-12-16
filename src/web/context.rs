use crate::{
    db::{Db, ViewTracker},
    i18n::UiText,
    models::{ForumStats, SubnavShortcut},
    normalize_base_path,
    permissions::Actor,
    prefix_url,
    security::{
        cookie_name, cookie_secure_flag, cookie_value, generate_token, CspNonce, RateLimiter,
        VISITOR_COOKIE,
    },
};
use askama::Template;
use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use std::path::{Path, PathBuf};
use std::time::Instant;

const SESSION_COOKIE: &str = "neoforum_session";

#[derive(Clone)]
pub struct AppState {
    pub(crate) db: Db,
    pub(crate) view_tracker: ViewTracker,
    pub(crate) rate_limiter: RateLimiter,
    pub(crate) db_path: String,
    pub(crate) uploads_dir: PathBuf,
    pub(crate) bind_addr: String,
    pub(crate) base_path: String,
}

impl AppState {
    pub fn new(db: Db) -> Self {
        Self::with_config(db, ":memory:".into(), "127.0.0.1:8080".into())
    }

    pub fn with_config(db: Db, db_path: String, bind_addr: String) -> Self {
        let uploads_dir = default_uploads_dir(&db_path);
        Self {
            db,
            view_tracker: ViewTracker::new(),
            rate_limiter: RateLimiter::new(),
            db_path,
            uploads_dir,
            bind_addr,
            base_path: String::new(),
        }
    }

    pub fn flush_pending_views(&self) -> rusqlite::Result<usize> {
        self.view_tracker.flush_to_db(&self.db)
    }

    pub fn prune_expired_mail_logs(&self) -> rusqlite::Result<usize> {
        self.db.prune_expired_mail_logs()
    }

    pub fn with_uploads_dir(mut self, uploads_dir: impl Into<PathBuf>) -> Self {
        self.uploads_dir = uploads_dir.into();
        self
    }

    pub fn with_base_path(mut self, base_path: &str) -> Self {
        self.base_path = normalize_base_path(base_path);
        self
    }

    pub(crate) fn url(&self, path: &str) -> String {
        prefix_url(&self.base_path, path)
    }

    pub(crate) fn cookie_path(&self) -> &str {
        if self.base_path.is_empty() {
            "/"
        } else {
            &self.base_path
        }
    }
}

fn default_uploads_dir(db_path: &str) -> PathBuf {
    if db_path == ":memory:" {
        return PathBuf::from("static/uploads");
    }
    let parent = Path::new(db_path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join("uploads")
}

pub(crate) struct SessionView {
    pub(crate) user_id: Option<i64>,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) is_admin: bool,
    pub(crate) is_moderator: bool,
    pub(crate) is_forum_moderator: bool,
    pub(crate) csrf_token: String,
}

impl SessionView {
    pub(crate) fn actor(&self) -> Actor {
        Actor {
            user_id: self.user_id,
            is_admin: self.is_admin,
            is_moderator: self.is_moderator,
            is_forum_moderator: self.is_forum_moderator,
            is_banned: false,
        }
    }
}

pub(crate) struct PageChrome {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) session: SessionView,
}

pub(crate) fn session_token(headers: &HeaderMap) -> Option<String> {
    cookie_value(headers, &cookie_name(SESSION_COOKIE))
}

pub(crate) fn email_verification_banner_visible(
    state: &AppState,
    user_id: Option<i64>,
    is_admin: bool,
    is_moderator: bool,
) -> bool {
    user_id.is_some_and(|user_id| {
        let mail_settings = state.db.mail_settings();
        mail_settings.is_enabled()
            && mail_settings.require_email_verification
            && !is_admin
            && !is_moderator
            && !state.db.is_user_email_verified(user_id).unwrap_or(false)
    })
}

pub(crate) fn set_session_email_verification_banner(
    state: &AppState,
    headers: &HeaderMap,
    ui: &mut UiText,
) {
    let session = session_token(headers).and_then(|token| {
        state
            .db
            .session_context(&token)
            .map_err(|err| tracing::error!(?err, "failed to load session for verification notice"))
            .ok()
            .flatten()
    });
    ui.show_email_verification_banner = session.is_some_and(|session| {
        email_verification_banner_visible(
            state,
            Some(session.user_id),
            session.is_admin,
            session.is_moderator,
        )
    });
}

pub(crate) fn load_page_chrome(state: &AppState, headers: &HeaderMap) -> PageChrome {
    let mut ui = ui_text(state);
    let settings = state.db.forum_extended_settings();
    let navigation = settings.navigation;
    ui.nav_show_trending = navigation.trending;
    ui.nav_show_forums = navigation.forums;
    ui.nav_show_latest = navigation.latest;
    ui.nav_show_unanswered = navigation.unanswered;
    ui.nav_show_top = navigation.top;
    ui.nav_show_guides = navigation.guides;
    let mobile_custom_links_configured = settings.site_navigation_custom_links_configured;
    let site_navigation = settings.site_navigation;
    ui.site_nav_show_home = site_navigation.home;
    ui.site_nav_show_top = site_navigation.top;
    ui.site_nav_show_guides = site_navigation.guides;
    ui.site_custom_nav_links = site_navigation
        .custom_links
        .into_iter()
        .map(|mut link| {
            if link.url.starts_with('/') {
                link.url = state.url(&link.url);
            }
            link
        })
        .collect();
    if mobile_custom_links_configured {
        ui.mobile_site_custom_nav_links = ui.site_custom_nav_links.clone();
    }
    let (site_name, logo_url) = branded(state);
    ui.mobile_brand_short = site_name
        .split_whitespace()
        .last()
        .unwrap_or(&site_name)
        .to_string();
    let social_links = settings.social_links;
    ui.mobile_drawer_social_links = [
        (
            "website",
            social_links.website,
            ui.drawer_social_website.clone(),
        ),
        (
            "facebook",
            social_links.facebook,
            ui.drawer_social_facebook.clone(),
        ),
        ("x", social_links.x, ui.drawer_social_x.clone()),
        (
            "linkedin",
            social_links.linkedin,
            ui.drawer_social_linkedin.clone(),
        ),
        (
            "youtube",
            social_links.youtube,
            ui.drawer_social_youtube.clone(),
        ),
        (
            "github",
            social_links.github,
            ui.drawer_social_github.clone(),
        ),
        (
            "discord",
            social_links.discord,
            ui.drawer_social_discord.clone(),
        ),
    ]
    .into_iter()
    .filter(|(_, href, _)| !href.is_empty())
    .map(|(kind, href, label)| crate::i18n::MobileDrawerSocialLink {
        kind: kind.into(),
        href,
        label,
    })
    .collect();
    let session = match session_token(headers).and_then(|token| {
        state
            .db
            .session_context(&token)
            .map_err(|err| tracing::error!(?err, "failed to load session context"))
            .ok()
            .flatten()
    }) {
        Some(ctx) => {
            let account_avatar_url = if ctx.avatar_url.starts_with('/') {
                state.url(&ctx.avatar_url)
            } else {
                ctx.avatar_url
            };
            SessionView {
                user_id: Some(ctx.user_id),
                account_name: ctx.username,
                account_avatar_url,
                is_admin: ctx.is_admin,
                is_moderator: ctx.is_moderator,
                is_forum_moderator: ctx.is_forum_moderator,
                csrf_token: ctx.csrf_token,
            }
        }
        None => SessionView {
            user_id: None,
            account_name: ui.sign_in.clone(),
            account_avatar_url: String::new(),
            is_admin: false,
            is_moderator: false,
            is_forum_moderator: false,
            csrf_token: String::new(),
        },
    };
    ui.can_create_threads = session.user_id.is_some()
        && state
            .db
            .list_postable_forums_for(session.actor())
            .map(|forums| !forums.is_empty())
            .unwrap_or(false);
    ui.show_email_verification_banner = email_verification_banner_visible(
        state,
        session.user_id,
        session.is_admin,
        session.is_moderator,
    );
    ui.is_moderator = session.is_moderator;
    ui.is_forum_moderator = session.is_forum_moderator;
    let mut subnav_categories: Vec<_> = state
        .db
        .list_categories_for(session.actor())
        .unwrap_or_default()
        .into_iter()
        .filter(|category| category.subnav_enabled && category.node_type != "link")
        .collect();
    subnav_categories.sort_by_key(|category| {
        if category.subnav_order > 0 {
            category.subnav_order
        } else {
            category.sort_order
        }
    });
    ui.category_subnav_links = subnav_categories
        .into_iter()
        .map(|category| {
            let url = state.url(&category.url());
            let label = if category.subnav_label.trim().is_empty() {
                category.name
            } else {
                category.subnav_label
            };
            SubnavShortcut {
                id: category.id,
                label,
                url,
            }
        })
        .collect();
    PageChrome {
        ui,
        base_path: state.base_path.clone(),
        site_name,
        logo_url,
        session,
    }
}

pub(crate) fn db_error_response(
    state: &AppState,
    err: rusqlite::Error,
    context: &'static str,
) -> Response {
    tracing::error!(?err, context, "database operation failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        ui_text(state).error_internal,
    )
        .into_response()
}

pub(crate) fn session_cookie_response(
    response: Response,
    token: &str,
    cookie_path: &str,
) -> Response {
    session_cookie_response_with_persistence(response, token, cookie_path, true)
}

pub(crate) fn session_cookie_response_with_persistence(
    mut response: Response,
    token: &str,
    cookie_path: &str,
    remember_me: bool,
) -> Response {
    let secure = cookie_secure_flag();
    let max_age = if remember_me { "; Max-Age=1209600" } else { "" };
    let value = format!(
        "{}={token}; Path={cookie_path}; HttpOnly; SameSite=Strict{max_age}{secure}",
        cookie_name(SESSION_COOKIE)
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

pub(crate) fn clear_session_cookie(mut response: Response, cookie_path: &str) -> Response {
    let secure = cookie_secure_flag();
    let value = format!(
        "{}=; Path={cookie_path}; HttpOnly; SameSite=Strict; Max-Age=0{secure}",
        cookie_name(SESSION_COOKIE)
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

pub(crate) fn visitor_cookie_response(
    mut response: Response,
    token: &str,
    cookie_path: &str,
) -> Response {
    let secure = cookie_secure_flag();
    let value = format!(
        "{}={token}; Path={cookie_path}; HttpOnly; SameSite=Lax; Max-Age=86400{secure}",
        cookie_name(VISITOR_COOKIE)
    );
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

pub(crate) fn branded(state: &AppState) -> (String, String) {
    let (name, logo) = state.db.forum_settings().unwrap_or_else(|err| {
        tracing::error!(?err, "failed to load forum branding settings");
        ("NeoForum".into(), String::new())
    });
    let resolved_logo = if logo.is_empty() {
        logo
    } else {
        state.url(&logo)
    };
    (name, resolved_logo)
}

pub(crate) fn ui_text(state: &AppState) -> UiText {
    UiText::new(&state.db.forum_language())
}

pub(crate) fn default_stats(db: &Db) -> ForumStats {
    db.get_stats().unwrap_or_else(|err| {
        tracing::error!(?err, "failed to load forum stats");
        ForumStats {
            total_threads: 0,
            total_posts: 0,
            total_users: 0,
            unanswered_threads: 0,
            site_tagline: String::new(),
            announcement_text: String::new(),
            announcement_style: "info".into(),
            analytics_ga_id: String::new(),
        }
    })
}

pub(crate) fn render_html<T: Template>(tmpl: T) -> Response {
    render_html_status_with_nonce(StatusCode::OK, tmpl, "")
}

pub(crate) fn render_html_with_nonce<T: Template, F: FnOnce(String) -> T>(
    needs_nonce: bool,
    build: F,
) -> Response {
    let nonce = if needs_nonce {
        generate_token()
    } else {
        String::new()
    };
    render_html_status_with_nonce(StatusCode::OK, build(nonce.clone()), &nonce)
}

pub(crate) fn render_html_status<T: Template>(status: StatusCode, tmpl: T) -> Response {
    render_html_status_with_nonce(status, tmpl, "")
}

pub(crate) fn render_html_status_with_nonce<T: Template>(
    status: StatusCode,
    tmpl: T,
    csp_nonce: &str,
) -> Response {
    match tmpl.render() {
        Ok(html) => {
            let mut response = (status, Html(html)).into_response();
            if !csp_nonce.is_empty() {
                response
                    .extensions_mut()
                    .insert(CspNonce(csp_nonce.to_string()));
            }
            response
        }
        Err(err) => {
            tracing::error!(?err, "template render failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error").into_response()
        }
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
    let raw_path = req.uri().path();
    let path = if state.base_path.is_empty() {
        raw_path
    } else {
        raw_path
            .strip_prefix(&state.base_path)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .unwrap_or(raw_path)
    };
    let bypass = path == "/install"
        || path == "/admin/setup"
        || path == "/healthz"
        || path == "/robots.txt"
        || path == "/rss.xml"
        || path.ends_with("/rss.xml")
        || path == "/sitemap.xml"
        || path.starts_with("/static/");
    if !bypass && !state.db.has_admin().unwrap_or(false) {
        return Redirect::to(&state.url("/install")).into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::session_cookie_response_with_persistence;
    use axum::{http::StatusCode, response::IntoResponse};

    #[test]
    fn remember_me_controls_cookie_persistence() {
        let persistent = session_cookie_response_with_persistence(
            StatusCode::OK.into_response(),
            "session-token",
            "/",
            true,
        );
        let session_only = session_cookie_response_with_persistence(
            StatusCode::OK.into_response(),
            "session-token",
            "/",
            false,
        );

        let persistent_cookie = persistent
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        let session_cookie = session_only
            .headers()
            .get(axum::http::header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(persistent_cookie.contains("Max-Age=1209600"));
        assert!(!session_cookie.contains("Max-Age="));
    }
}
