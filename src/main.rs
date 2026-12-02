mod db;
mod i18n;
mod mail;
mod markdown;
mod models;
mod ops;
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

fn build_router(state: AppState) -> Router {
    Router::new()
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
        .route(
            "/users/{id}/revoke-sessions",
            post(admin::revoke_user_sessions_action),
        )
        .route("/profile/signature", post(actions::update_signature_action))
        .route("/account", get(actions::account_profile_page))
        .route(
            "/account/profile",
            post(actions::update_account_profile_action).layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route("/account/security", get(actions::account_security_page))
        .route("/account/email", post(actions::update_account_email_action))
        .route(
            "/account/password",
            post(actions::change_account_password_action),
        )
        .route(
            "/account/revoke-sessions",
            post(actions::revoke_other_sessions_action),
        )
        .route(
            "/account/resend-verification",
            post(actions::resend_verification_action),
        )
        .route(
            "/forgot-password",
            get(admin::forgot_password_page).post(admin::forgot_password_action),
        )
        .route(
            "/reset-password/{token}",
            get(admin::reset_password_page).post(admin::reset_password_action),
        )
        .route("/verify-email/{token}", get(admin::verify_email_page))
        .route("/bookmarks", get(forum::bookmarks_page))
        .route("/search", get(actions::search_htmx))
        .route("/admin", get(admin::admin_dashboard))
        .route(
            "/admin/settings",
            get(admin::admin_settings_page)
                .post(admin::admin_settings_action)
                .layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route("/admin/email", get(admin::admin_email_page))
        .route(
            "/admin/email/settings",
            post(admin::admin_email_settings_action),
        )
        .route("/admin/email/test", post(admin::admin_email_test_action))
        .route(
            "/admin/email/templates/{key}",
            post(admin::admin_email_template_save_action).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/admin/email/templates/{key}/reset",
            post(admin::admin_email_template_reset_action),
        )
        .route("/admin/forums", get(admin::admin_forums_page))
        .route("/admin/categories", post(admin::admin_create_category))
        .route(
            "/admin/categories/{id}/edit",
            post(admin::admin_update_category),
        )
        .route(
            "/admin/categories/{id}/move",
            post(admin::admin_move_category),
        )
        .route(
            "/admin/categories/{id}/delete",
            post(admin::admin_delete_category),
        )
        .route("/admin/members", get(admin::admin_members_page))
        .route("/admin/moderation", get(admin::admin_moderation_page))
        .route(
            "/admin/reports/{id}/resolve",
            post(admin::resolve_report_action),
        )
        .route("/admin/system", get(admin::admin_system_page))
        .route("/admin/system/backup", post(admin::admin_download_backup))
        .route(
            "/admin/system/purge-sessions",
            post(admin::admin_purge_sessions),
        )
        .route(
            "/install",
            get(admin::install_page)
                .post(admin::install_action)
                .layer(DefaultBodyLimit::max(512 * 1024)),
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
        .with_state(state)
}

fn print_usage() {
    println!(
        "NeoForum CLI\n\n\
         Usage:\n\
         \x20 neo_forum [serve]              Start the HTTP forum server\n\
         \x20 neo_forum backup <output.db>   Create a verified online SQLite backup\n\
         \x20 neo_forum restore <backup.db>  Verify and restore a SQLite backup (saves a .bak rollback copy)\n\
         \x20 neo_forum doctor               Check SQLite integrity, schema version, and forum counts\n\
         \x20 neo_forum --help               Show this help message\n\n\
         Environment variables:\n\
         \x20 NEOFORUM_BIND                  Bind address (default: 127.0.0.1:8080)\n\
         \x20 NEOFORUM_DB                    SQLite database path (default: neo_forum.db)\n\
         \x20 NEOFORUM_COOKIE_SECURE=1       Enable Secure cookies and HSTS behind HTTPS\n\
         \x20 NEOFORUM_TRUST_PROXY=1         Trust X-Forwarded-For / X-Real-IP behind a reverse proxy"
    );
}

#[tokio::main]
async fn main() {
    let config = Config::from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(cmd) = args.first().map(String::as_str) {
        match cmd {
            "-h" | "--help" | "help" => {
                print_usage();
                return;
            }
            "backup" => {
                let Some(dest) = args.get(1) else {
                    eprintln!("Usage: neo_forum backup <output.db>");
                    std::process::exit(2);
                };
                match ops::backup_database(&config.db_path, dest) {
                    Ok(path) => {
                        println!("Backup verified and written to {}", path.display());
                        return;
                    }
                    Err(err) => {
                        eprintln!("Backup failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "restore" => {
                let Some(src) = args.get(1) else {
                    eprintln!("Usage: neo_forum restore <backup.db>");
                    std::process::exit(2);
                };
                match ops::restore_database(src, &config.db_path) {
                    Ok(safety) => {
                        println!("Database restored cleanly to {}", config.db_path);
                        if let Some(bak) = safety {
                            println!("Previous database saved to {}", bak.display());
                        }
                        return;
                    }
                    Err(err) => {
                        eprintln!("Restore failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "doctor" => match ops::run_doctor(&config.db_path) {
                Ok(report) => {
                    println!("Database:       {}", config.db_path);
                    println!("Integrity:      {}", report.integrity);
                    println!("Journal mode:   {}", report.journal_mode);
                    println!("Schema version: v{}", report.schema_version);
                    println!("Admins:         {}", report.admin_count);
                    println!("Categories:     {}", report.category_count);
                    println!("Threads:        {}", report.thread_count);
                    println!("Posts:          {}", report.post_count);
                    println!("Users:          {}", report.user_count);
                    println!("Open reports:   {}", report.open_reports);
                    if report.integrity != "ok" {
                        std::process::exit(1);
                    }
                    return;
                }
                Err(err) => {
                    eprintln!("Doctor check failed: {err}");
                    std::process::exit(1);
                }
            },
            "serve" => {}
            other => {
                eprintln!("Unknown command: {other}\n");
                print_usage();
                std::process::exit(2);
            }
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "neo_forum=info".into()),
        )
        .init();

    let db = Db::open(&config.db_path).expect("Failed to initialize SQLite database");
    let state = AppState::with_config(db, config.db_path.clone(), config.bind_addr.clone());
    let app = build_router(state);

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

#[cfg(test)]
mod http_integration_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    struct HttpResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    }

    impl HttpResponse {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }

        fn cookie(&self, name: &str) -> Option<String> {
            let prefix = format!("{name}=");
            for (k, v) in &self.headers {
                if k.eq_ignore_ascii_case("set-cookie") {
                    if let Some(rest) = v.strip_prefix(&prefix) {
                        let val = rest.split(';').next().unwrap_or("");
                        if !val.is_empty() {
                            return Some(val.to_string());
                        }
                    }
                }
            }
            None
        }
    }

    async fn send_http(
        addr: SocketAddr,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        extra_headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> HttpResponse {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let body_bytes = body.unwrap_or("").as_bytes();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n"
        );
        if let Some(c) = cookie {
            req.push_str(&format!("Cookie: {c}\r\n"));
        }
        for (k, v) in extra_headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if body.is_some() {
            req.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
            req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        if !body_bytes.is_empty() {
            stream.write_all(body_bytes).await.unwrap();
        }
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let raw = String::from_utf8_lossy(&buf);
        let (head, body_part) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let mut lines = head.lines();
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let headers = lines
            .filter_map(|line| {
                let (k, v) = line.split_once(':')?;
                Some((k.trim().to_string(), v.trim().to_string()))
            })
            .collect();
        HttpResponse {
            status,
            headers,
            body: body_part.to_string(),
        }
    }

    fn extract_hidden_csrf(html: &str) -> String {
        let needle = "name=\"csrf_token\" value=\"";
        let start = html.find(needle).expect("csrf_token hidden input") + needle.len();
        let rest = &html[start..];
        let end = rest.find('"').expect("closing quote");
        rest[..end].to_string()
    }

    #[tokio::test]
    async fn full_forum_http_lifecycle_works_end_to_end() {
        let db = Db::open(":memory:").unwrap();
        let app = build_router(AppState::new(db));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });

        // 1. Health check + security headers
        let res = send_http(addr, "GET", "/healthz", None, &[], None).await;
        assert_eq!(res.status, 200);
        assert_eq!(res.body, "ok");
        assert_eq!(res.header("x-frame-options"), Some("DENY"));
        assert_eq!(res.header("x-content-type-options"), Some("nosniff"));
        assert!(res.header("content-security-policy").is_some());

        // 2. Uninstalled forum redirects to /install
        let res = send_http(addr, "GET", "/", None, &[], None).await;
        assert_eq!(res.status, 303);
        assert_eq!(res.header("location"), Some("/install"));

        // 3. GET /install auto-detects Accept-Language and redirects to /install?lang=...
        let tr_redir = send_http(
            addr,
            "GET",
            "/install",
            None,
            &[("Accept-Language", "tr-TR,tr;q=0.9,en;q=0.8")],
            None,
        )
        .await;
        assert_eq!(tr_redir.status, 303);
        assert_eq!(tr_redir.header("location"), Some("/install?lang=tr"));

        let en_redir = send_http(addr, "GET", "/install", None, &[], None).await;
        assert_eq!(en_redir.status, 303);
        assert_eq!(en_redir.header("location"), Some("/install?lang=en"));

        // GET /install?lang=en issues pre-auth CSRF cookie
        let res = send_http(addr, "GET", "/install?lang=en", None, &[], None).await;
        assert_eq!(res.status, 200);
        let auth_csrf = res.cookie("neoforum_auth_csrf").expect("auth csrf cookie");
        assert_eq!(extract_hidden_csrf(&res.body), auth_csrf);

        // 4. POST /install without CSRF is rejected with 403
        let bad_install = send_http(
            addr,
            "POST",
            "/install",
            None,
            &[],
            Some("forum_name=TestForum&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=supersecret1234&password_confirm=supersecret1234&csrf_token=wrong"),
        )
        .await;
        assert_eq!(bad_install.status, 403);

        // 5. POST /install with valid CSRF creates admin and issues session cookie
        let auth_cookie = format!("neoforum_auth_csrf={auth_csrf}");
        let install_body = format!(
            "forum_name=TestForum&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=supersecret1234&password_confirm=supersecret1234&csrf_token={auth_csrf}"
        );
        let ok_install = send_http(
            addr,
            "POST",
            "/install",
            Some(&auth_cookie),
            &[],
            Some(&install_body),
        )
        .await;
        assert_eq!(ok_install.status, 303);
        assert_eq!(ok_install.header("location"), Some("/admin"));
        let session = ok_install
            .cookie("neoforum_session")
            .expect("session cookie");
        let sess_cookie = format!("neoforum_session={session}");

        // 6. GET /admin -> extract session CSRF token -> create category
        let admin_page = send_http(addr, "GET", "/admin", Some(&sess_cookie), &[], None).await;
        assert_eq!(admin_page.status, 200);
        let csrf = extract_hidden_csrf(&admin_page.body);
        let cat_body = format!("name=Rust&description=Rust+discussions&csrf_token={csrf}");
        let cat_res = send_http(
            addr,
            "POST",
            "/admin/categories",
            Some(&sess_cookie),
            &[],
            Some(&cat_body),
        )
        .await;
        assert_eq!(cat_res.status, 303);

        // 7. Create thread, post reply, edit reply, bookmark, and report
        let thread_body =
            format!("category_id=1&prefix=News&title=Hello+NeoForum&body=First+thread+body&csrf_token={csrf}");
        let t_res = send_http(
            addr,
            "POST",
            "/new",
            Some(&sess_cookie),
            &[],
            Some(&thread_body),
        )
        .await;
        assert_eq!(t_res.status, 303);
        let thread_url = t_res.header("location").unwrap().to_string();
        assert!(thread_url.starts_with("/threads/hello-neoforum.1/"));

        let reply_body = format!("body=Second+post+reply&csrf_token={csrf}");
        let r_res = send_http(
            addr,
            "POST",
            "/threads/1/reply",
            Some(&sess_cookie),
            &[],
            Some(&reply_body),
        )
        .await;
        assert_eq!(r_res.status, 200);
        assert!(r_res.body.contains("Second post reply"));

        let edit_body = format!("body=Edited+reply+content&csrf_token={csrf}");
        let e_res = send_http(
            addr,
            "POST",
            "/posts/2/edit",
            Some(&sess_cookie),
            &[],
            Some(&edit_body),
        )
        .await;
        assert_eq!(e_res.status, 303);

        let bm_res = send_http(
            addr,
            "POST",
            "/posts/2/bookmark",
            Some(&sess_cookie),
            &[("X-CSRF-Token", &csrf)],
            None,
        )
        .await;
        assert_eq!(bm_res.status, 200);
        assert!(bm_res.body.contains("is-bookmarked"));

        let rep_res = send_http(
            addr,
            "POST",
            "/posts/2/report",
            Some(&sess_cookie),
            &[("X-CSRF-Token", &csrf)],
            None,
        )
        .await;
        assert_eq!(rep_res.status, 200);

        // 8. Lock thread -> replying must return 403 Forbidden
        let lock_body = format!("csrf_token={csrf}");
        let lock_res = send_http(
            addr,
            "POST",
            "/threads/1/lock",
            Some(&sess_cookie),
            &[],
            Some(&lock_body),
        )
        .await;
        assert_eq!(lock_res.status, 303);

        let blocked_reply = send_http(
            addr,
            "POST",
            "/threads/1/reply",
            Some(&sess_cookie),
            &[],
            Some(&reply_body),
        )
        .await;
        assert_eq!(blocked_reply.status, 403);

        // 9. Verify profile, bookmarks, and admin report queue + audit log render cleanly
        let prof = send_http(addr, "GET", "/u/admin", Some(&sess_cookie), &[], None).await;
        assert_eq!(prof.status, 200);
        assert!(prof.body.contains("Hello NeoForum"));

        let bms = send_http(addr, "GET", "/bookmarks", Some(&sess_cookie), &[], None).await;
        assert_eq!(bms.status, 200);
        assert!(bms.body.contains("Edited reply content"));

        let admin_after = send_http(addr, "GET", "/admin", Some(&sess_cookie), &[], None).await;
        assert_eq!(admin_after.status, 200);
        assert!(admin_after.body.contains("Locked thread"));
        assert!(admin_after.body.contains("Hello NeoForum"));

        let admin_mod = send_http(
            addr,
            "GET",
            "/admin/moderation",
            Some(&sess_cookie),
            &[],
            None,
        )
        .await;
        assert_eq!(admin_mod.status, 200);
        assert!(admin_mod.body.contains("Locked thread"));

        let acct = send_http(addr, "GET", "/account", Some(&sess_cookie), &[], None).await;
        assert_eq!(acct.status, 200);

        // 10. Admin email console: save Postmark/Resend config, verify secret is never echoed in HTML, save custom HTML template
        let mail_save = format!(
            "site_base_url=https%3A%2F%2Fforum.example.com&provider=postmark&from_name=NeoForum&from_email=noreply%40example.com&reply_to=&smtp_host=&smtp_port=587&smtp_security=starttls&smtp_username=&smtp_password=&api_key=pm_super_secret_999&mailgun_domain=&mailgun_region=us&postmark_stream=outbound&require_email_verification_present=1&send_welcome_email_present=1&csrf_token={csrf}"
        );
        let ms_res = send_http(
            addr,
            "POST",
            "/admin/email/settings",
            Some(&sess_cookie),
            &[],
            Some(&mail_save),
        )
        .await;
        assert_eq!(ms_res.status, 303);

        let email_page =
            send_http(addr, "GET", "/admin/email", Some(&sess_cookie), &[], None).await;
        assert_eq!(email_page.status, 200);
        assert!(email_page.body.contains("Postmark"));
        assert!(!email_page.body.contains("pm_super_secret_999"));

        let tpl_body = format!(
            "subject=Custom+Reset+Title&html_body=%3Ch1%3ECustom+HTML%3C%2Fh1%3E&text_body=&csrf_token={csrf}"
        );
        let tpl_res = send_http(
            addr,
            "POST",
            "/admin/email/templates/password_reset",
            Some(&sess_cookie),
            &[],
            Some(&tpl_body),
        )
        .await;
        assert_eq!(tpl_res.status, 303);

        // 11. Staff-only forum must be hidden (404) from guests and search, visible to admin
        let staff_cat_body = format!(
            "node_type=forum&name=Staff+Lounge&description=Internal+only&display_in_list_present=1&display_in_list=1&view_access=staff&post_access=staff&reply_access=staff&csrf_token={csrf}"
        );
        let sc_res = send_http(
            addr,
            "POST",
            "/admin/categories",
            Some(&sess_cookie),
            &[],
            Some(&staff_cat_body),
        )
        .await;
        assert_eq!(sc_res.status, 303);

        let guest_forums = send_http(addr, "GET", "/forums", None, &[], None).await;
        assert_eq!(guest_forums.status, 200);
        assert!(!guest_forums.body.contains("Staff Lounge"));

        let guest_staff_direct =
            send_http(addr, "GET", "/forums/staff-lounge.2/", None, &[], None).await;
        assert_eq!(guest_staff_direct.status, 404);

        let admin_forums = send_http(addr, "GET", "/forums", Some(&sess_cookie), &[], None).await;
        assert_eq!(admin_forums.status, 200);
        assert!(admin_forums.body.contains("Staff Lounge"));

        // 12. Public forgot-password & invalid reset/verify token endpoints render cleanly
        let fp = send_http(addr, "GET", "/forgot-password", None, &[], None).await;
        assert_eq!(fp.status, 200);
        assert!(fp.body.contains("Send reset link"));

        let bad_reset = send_http(
            addr,
            "GET",
            "/reset-password/invalidtokenvalue000000000000000000",
            None,
            &[],
            None,
        )
        .await;
        assert_eq!(bad_reset.status, 200);
        assert!(bad_reset.body.contains("invalid or has expired"));

        let bad_verify = send_http(
            addr,
            "GET",
            "/verify-email/invalidtokenvalue000000000000000000",
            None,
            &[],
            None,
        )
        .await;
        assert_eq!(bad_verify.status, 200);
        assert!(bad_verify.body.contains("invalid or has expired"));
    }
}
