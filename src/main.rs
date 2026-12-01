mod db;
mod i18n;
mod markdown;
mod models;
mod permissions;
mod security;
mod web;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    response::Redirect,
    routing::{get, post},
    Router,
};
use std::net::SocketAddr;
use tower_http::{compression::CompressionLayer, services::ServeDir};

use crate::db::Db;
use crate::security::security_headers_middleware;
use crate::web::{
    actions, admin,
    context::{installation_guard, timing_middleware, AppState},
    forum,
};

struct Config {
    bind_addr: String,
    db_path: String,
}

impl Config {
    fn from_env() -> Self {
        let bind_addr = std::env::var("NEOFORUM_BIND")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "127.0.0.1:8080".into());
        let db_path = std::env::var("NEOFORUM_DB")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "neo_forum.db".into());
        Self { bind_addr, db_path }
    }
}

async fn healthz() -> &'static str {
    "ok"
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "neo_forum=info".into()),
        )
        .init();

    let config = Config::from_env();
    let db = Db::open(&config.db_path).expect("Failed to initialize SQLite database");
    let state = AppState::new(db);

    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/", get(forum::index_trending))
        .route("/trending", get(forum::index_trending))
        .route("/new-posts", get(forum::new_posts_page))
        .route("/unanswered", get(forum::unanswered_page))
        .route("/wikipost", get(forum::wikipost_page))
        .route("/forums", get(forum::forum_list_page))
        .route("/forums/", get(forum::forum_list_page))
        .route("/forums/{slug_id}", get(forum::category_page_noslash))
        .route("/forums/{slug_id}/", get(forum::category_page))
        .route("/f/{slug}", get(forum::legacy_category_redirect))
        .route("/threads/{slug_id}", get(forum::thread_page_noslash))
        .route("/threads/{slug_id}/", get(forum::thread_page))
        .route("/threads/{id}/reply", post(actions::add_reply_htmx))
        .route("/threads/{id}/preview", get(actions::preview_htmx))
        .route("/threads/{id}/pin", post(actions::toggle_pin_action))
        .route("/threads/{id}/lock", post(actions::toggle_lock_action))
        .route("/threads/{id}/delete", post(actions::delete_thread_action))
        .route("/d/{id_slug}", get(forum::legacy_thread_redirect))
        .route("/d/{id}/reply", post(actions::add_reply_htmx))
        .route(
            "/new",
            get(actions::new_thread_form).post(actions::create_thread_action),
        )
        .route("/posts/{id}", get(forum::post_permalink_redirect))
        .route(
            "/posts/{id}/edit",
            get(actions::edit_post_form).post(actions::edit_post_action),
        )
        .route("/posts/{id}/react", post(actions::react_htmx))
        .route("/posts/{id}/bookmark", post(actions::toggle_bookmark_htmx))
        .route("/posts/{id}/report", post(actions::report_post_htmx))
        .route("/posts/{id}/delete", post(actions::delete_post_action))
        .route("/u/{username}", get(forum::user_profile_page))
        .route(
            "/users/{id}/moderator",
            post(admin::toggle_moderator_action),
        )
        .route("/users/{id}/ban", post(admin::toggle_ban_action))
        .route("/profile/signature", post(actions::update_signature_action))
        .route("/bookmarks", get(forum::bookmarks_page))
        .route("/search", get(actions::search_htmx))
        .route("/admin", get(admin::admin_entry))
        .route(
            "/admin/reports/{id}/resolve",
            post(admin::resolve_report_action),
        )
        .route(
            "/install",
            get(admin::install_page).post(admin::install_action),
        )
        .route("/admin/setup", get(|| async { Redirect::to("/install") }))
        .route(
            "/admin/login",
            get(admin::admin_login_page).post(admin::admin_login_action),
        )
        .route(
            "/login",
            get(admin::admin_login_page).post(admin::admin_login_action),
        )
        .route(
            "/register",
            get(admin::register_page).post(admin::register_action),
        )
        .route("/admin/settings", post(admin::admin_settings_action))
        .route("/admin/categories", post(admin::admin_create_category))
        .route("/logout", post(admin::logout))
        .nest_service("/static", ServeDir::new("static"))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            installation_guard,
        ))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(middleware::from_fn(timing_middleware))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(CompressionLayer::new())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&config.bind_addr)
        .await
        .unwrap_or_else(|err| panic!("Failed to bind {}: {}", config.bind_addr, err));
    tracing::info!(bind = %config.bind_addr, db = %config.db_path, "NeoForum listening");
    println!("NeoForum running at http://{}", config.bind_addr);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .unwrap();
}
