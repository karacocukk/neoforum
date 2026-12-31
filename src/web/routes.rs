use crate::security::security_headers_middleware;
use crate::web::{
    account, actions, admin, auth,
    context::{installation_guard, timing_middleware, AppState},
    forum, install,
};
use axum::{
    extract::{DefaultBodyLimit, State},
    middleware,
    response::Redirect,
    routing::{get, post},
    Router,
};
use std::path::Path;
use tower_http::{compression::CompressionLayer, services::ServeDir};

fn preserve_legacy_uploads(uploads_dir: &Path) {
    let legacy_dir = Path::new("static/uploads");
    if legacy_dir == uploads_dir || !legacy_dir.is_dir() {
        return;
    }
    if let Err(err) = std::fs::create_dir_all(uploads_dir) {
        tracing::warn!(?err, "could not create persistent uploads directory");
        return;
    }
    let entries = match std::fs::read_dir(legacy_dir) {
        Ok(entries) => entries,
        Err(err) => {
            tracing::warn!(?err, "could not read legacy uploads directory");
            return;
        }
    };
    for entry in entries.flatten() {
        let source = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(name) = source.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let is_safe_filename = !name.starts_with('.')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        let is_image = matches!(
            source.extension().and_then(|ext| ext.to_str()),
            Some("png" | "jpg" | "webp")
        );
        if !is_safe_filename || !is_image {
            continue;
        }
        let dest = uploads_dir.join(name);
        if dest.exists() {
            continue;
        }
        if let Err(err) = std::fs::copy(&source, dest) {
            tracing::warn!(
                ?err,
                file = name,
                "could not migrate a legacy uploaded image"
            );
        }
    }
}

async fn healthz() -> &'static str {
    "ok"
}

fn forum_routes(include_root: bool) -> Router<AppState> {
    let r = Router::new()
        .route("/healthz", get(healthz))
        .route("/robots.txt", get(forum::robots_txt))
        .route("/rss.xml", get(forum::rss_xml))
        .route("/sitemap.xml", get(forum::sitemap_xml))
        .route("/trending", get(forum::index_trending));
    let r = if include_root {
        r.route("/", get(forum::home_page))
    } else {
        r
    };
    r.route("/new-posts", get(forum::new_posts_page))
        .route("/tags", get(forum::tag_page))
        .route("/unanswered", get(forum::unanswered_page))
        .route("/guides", get(forum::guides_page))
        .route("/wikipost", get(forum::legacy_guides_redirect))
        .route("/wikipost/", get(forum::legacy_guides_redirect))
        .route("/forums", get(forum::forum_list_page))
        .route("/forums/", get(forum::forum_list_page))
        .route("/forums/{slug_id}", get(forum::category_page_noslash))
        .route("/forums/{slug_id}/", get(forum::category_page))
        .route("/forums/{slug_id}/rss.xml", get(forum::category_rss_xml))
        .route("/f/{slug}", get(forum::legacy_category_redirect))
        .route("/threads/{slug_id}", get(forum::thread_page_noslash))
        .route("/threads/{slug_id}/", get(forum::thread_page))
        .route("/threads/{id}/reply", post(actions::add_reply_htmx))
        .route(
            "/attachments",
            // The decoded image cap is admin-configurable (up to 20 MB); leave
            // room for the ~4/3 base64 inflation plus form overhead.
            post(actions::upload_attachment).layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route("/i/{id}", get(actions::short_attachment))
        .route("/threads/{id}/follow", post(actions::toggle_follow_thread))
        .route("/threads/{id}/read", post(actions::mark_thread_read_action))
        .route(
            "/threads/{id}/draft",
            get(actions::get_reply_draft).post(actions::save_reply_draft),
        )
        .route("/followed", get(forum::followed_threads_page))
        .route("/popular", get(forum::popular_threads_page))
        .route("/threads/{id}/preview", get(actions::preview_htmx))
        .route(
            "/preview-body",
            post(actions::preview_body_generic).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .route(
            "/threads/{id}/preview-body",
            post(actions::preview_body_htmx).layer(DefaultBodyLimit::max(128 * 1024)),
        )
        .route("/threads/{id}/pin", post(actions::toggle_pin_action))
        .route("/threads/{id}/lock", post(actions::toggle_lock_action))
        .route(
            "/threads/{id}/prefix",
            post(actions::set_thread_prefix_action),
        )
        .route("/threads/{id}/move", post(actions::move_thread_action))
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
        .route(
            "/posts/{id}/solution",
            post(actions::toggle_post_solution_action),
        )
        .route("/posts/{id}/hide", post(actions::set_post_hidden_action))
        .route("/posts/{id}/restore", post(actions::restore_post_action))
        .route("/u/{username}", get(forum::user_profile_page))
        .route("/bookmarks", get(forum::bookmarks_page))
        .route("/search", get(actions::search_htmx))
}

fn account_routes() -> Router<AppState> {
    Router::new()
        .route("/profile/signature", post(actions::update_signature_action))
        .route("/account", get(account::account_profile_page))
        .route("/account/export", get(account::export_account_data))
        .route("/notifications", get(account::notifications_page))
        .route("/notifications/{id}", get(account::open_notification))
        .route(
            "/notifications/{id}/read",
            post(account::mark_notification_read_action),
        )
        .route(
            "/notifications/read",
            post(account::mark_notifications_read),
        )
        .route(
            "/notifications/unread-count",
            get(account::unread_notification_count),
        )
        .route("/forums/read", post(account::mark_forums_read_action))
        .route(
            "/account/profile",
            post(account::update_account_profile_action).layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route("/account/security", get(account::account_security_page))
        .route("/account/delete", post(account::delete_account_action))
        .route("/account/email", post(account::update_account_email_action))
        .route(
            "/account/password",
            post(account::change_account_password_action),
        )
        .route(
            "/account/revoke-sessions",
            post(account::revoke_other_sessions_action),
        )
        .route(
            "/account/resend-verification",
            post(account::resend_verification_action),
        )
        .route(
            "/email/unsubscribe",
            get(account::email_unsubscribe_page).post(account::email_unsubscribe_action),
        )
}

fn auth_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/install",
            get(install::install_page)
                .post(install::install_action)
                .layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route(
            "/admin/setup",
            get(
                |State(state): State<AppState>| async move { Redirect::to(&state.url("/install")) },
            ),
        )
        .route(
            "/admin/login",
            get(auth::admin_login_page).post(auth::admin_login_action),
        )
        .route(
            "/login",
            get(auth::admin_login_page).post(auth::admin_login_action),
        )
        .route(
            "/register",
            get(auth::register_page).post(auth::register_action),
        )
        .route("/logout", post(auth::logout))
        .route(
            "/forgot-password",
            get(auth::forgot_password_page).post(auth::forgot_password_action),
        )
        .route(
            "/reset-password",
            get(auth::reset_password_page).post(auth::reset_password_action),
        )
        .route(
            "/verify-email",
            get(auth::verify_email_page).post(auth::verify_email_action),
        )
}

fn admin_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/users/{id}/moderator",
            post(admin::members::toggle_moderator_action),
        )
        .route("/users/{id}/ban", post(admin::members::toggle_ban_action))
        .route(
            "/users/{id}/clean-spam",
            post(admin::members::clean_spam_action),
        )
        .route("/users/{id}/mute", post(admin::members::mute_action))
        .route("/users/{id}/unmute", post(admin::members::unmute_action))
        .route("/users/{id}/warn", post(admin::members::warn_action))
        .route(
            "/users/{id}/revoke-sessions",
            post(admin::members::revoke_user_sessions_action),
        )
        .route("/admin", get(admin::admin_dashboard))
        .route("/admin/", get(admin::admin_dashboard))
        .route("/admin/settings", get(admin::admin_settings_index))
        .route(
            "/admin/settings/tags",
            get(admin::tags::admin_tags_page).post(admin::tags::admin_tags_action),
        )
        .route(
            "/admin/settings/general/{group}",
            get(admin::admin_settings_page),
        )
        .route(
            "/admin/settings/{group}",
            get(admin::admin_settings_legacy_group),
        )
        .route(
            "/admin/settings",
            post(admin::admin_settings_action).layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route("/admin/security", get(admin::admin_security_page))
        .route(
            "/admin/settings/security/{section}",
            get(admin::admin_security_section_page),
        )
        .route(
            "/admin/security/settings",
            post(admin::admin_security_settings_action),
        )
        .route("/admin/email", get(admin::email::admin_email_page))
        .route(
            "/admin/settings/email/{section}",
            get(admin::email::admin_email_section_page),
        )
        .route(
            "/admin/email/settings",
            post(admin::email::admin_email_settings_action),
        )
        .route(
            "/admin/email/test",
            post(admin::email::admin_email_test_action),
        )
        .route(
            "/admin/email/templates/{key}",
            post(admin::email::admin_email_template_save_action)
                .layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/admin/email/templates/{key}/reset",
            post(admin::email::admin_email_template_reset_action),
        )
        .route(
            "/admin/email/logs/retention",
            post(admin::email::admin_email_log_retention_action),
        )
        .route(
            "/admin/email/logs/clear",
            post(admin::email::admin_email_logs_clear_action),
        )
        .route("/admin/forums", get(admin::forums::admin_forums_page))
        .route(
            "/admin/categories",
            post(admin::forums::admin_create_category),
        )
        .route(
            "/admin/categories/{id}/update",
            post(admin::forums::admin_update_category),
        )
        .route(
            "/admin/categories/{id}/move",
            post(admin::forums::admin_move_category),
        )
        .route(
            "/admin/categories/{id}/delete",
            post(admin::forums::admin_delete_category),
        )
        .route("/admin/members", get(admin::members::admin_members_page))
        .route(
            "/admin/members/{id}/forum-moderation",
            get(admin::members::forum_moderation_page)
                .post(admin::members::update_forum_moderation_action),
        )
        .route(
            "/admin/moderation",
            get(admin::moderation::admin_moderation_page),
        )
        .route(
            "/admin/settings/moderation/{section}",
            get(admin::moderation::admin_moderation_section_page),
        )
        .route(
            "/admin/reports/{id}/resolve",
            post(admin::moderation::resolve_report_action),
        )
        .route(
            "/admin/queue/{id}/approve",
            post(admin::moderation::approve_pending_post_action),
        )
        .route(
            "/admin/queue/{id}/reject",
            post(admin::moderation::reject_pending_post_action),
        )
        .route(
            "/admin/queue/{id}/clean-spam",
            post(admin::moderation::clean_spam_from_queue_action),
        )
        .route(
            "/admin/trash/threads/{id}/restore",
            post(admin::moderation::restore_trashed_thread_action),
        )
        .route(
            "/admin/trash/threads/{id}/purge",
            post(admin::moderation::purge_trashed_thread_action),
        )
        .route(
            "/admin/trash/posts/{id}/restore",
            post(admin::moderation::restore_trashed_post_action),
        )
        .route(
            "/admin/trash/posts/{id}/purge",
            post(admin::moderation::purge_trashed_post_action),
        )
        .route("/admin/system", get(admin::admin_system_page))
        .route(
            "/admin/settings/system/{section}",
            get(admin::admin_system_section_page),
        )
        .route("/admin/system/backup", post(admin::admin_download_backup))
        .route(
            "/admin/system/backup-bundle",
            post(admin::admin_download_backup_bundle),
        )
        .route(
            "/admin/system/purge-sessions",
            post(admin::admin_purge_sessions),
        )
}

pub fn build_router(state: AppState) -> Router {
    preserve_legacy_uploads(&state.uploads_dir);
    let uploads_dir = state.uploads_dir.clone();
    let subroutes = |include_root: bool| {
        Router::new()
            .merge(forum_routes(include_root))
            .merge(account_routes())
            .merge(auth_routes())
            .merge(admin_routes())
            .nest_service(
                "/assets",
                ServeDir::new(uploads_dir.join("assets")).fallback(ServeDir::new("static/assets")),
            )
            .nest_service(
                "/static/uploads",
                ServeDir::new(uploads_dir.clone()).fallback(ServeDir::new("static/uploads")),
            )
            .nest_service("/static", ServeDir::new("static"))
    };

    let mounted = if state.base_path.is_empty() {
        subroutes(true)
    } else {
        let bp = &state.base_path;
        Router::new()
            .route("/healthz", get(healthz))
            .route(bp, get(forum::home_page))
            .route(&format!("{bp}/"), get(forum::home_page))
            .nest(bp, subroutes(false))
    };

    mounted
        .fallback(forum::not_found_page)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            installation_guard,
        ))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(middleware::from_fn(timing_middleware))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(CompressionLayer::new())
        .with_state(state)
}
