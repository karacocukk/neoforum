use neo_forum::{
    build_router,
    db::{Db, MailSettingsUpdate, NodeInput},
    AppState,
};
use std::net::SocketAddr;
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
    let has_host = extra_headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("host"));
    let mut req = if has_host {
        format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n")
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n"
        )
    };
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

fn json_ld_schema(body: &str, schema_type: &str) -> Option<serde_json::Value> {
    body.split("<script")
        .skip(1)
        .filter_map(|script| {
            let (attributes, script) = script.split_once('>')?;
            if !attributes.contains("application/ld+json") {
                return None;
            }
            let json = script.split_once("</script>")?.0;
            serde_json::from_str::<serde_json::Value>(json).ok()
        })
        .find(|schema| schema["@type"] == schema_type)
}

async fn spawn_app(state: AppState) -> SocketAddr {
    let app = build_router(state);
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
    addr
}

fn create_test_forum(db: &Db, name: &str, post_access: &str, reply_access: &str) -> i64 {
    db.create_node(
        1,
        &NodeInput {
            node_type: "forum",
            parent_id: None,
            name,
            custom_slug: None,
            description: "Permission test forum",
            sort_order: None,
            display_in_list: true,
            allow_posting: true,
            view_access: "everyone",
            post_access,
            reply_access,
            link_url: "",
            subnav_enabled: false,
            subnav_label: "",
            subnav_order: 0,
        },
    )
    .unwrap()
}

fn login_session(db: &Db, username: &str, password: &str) -> (String, String, i64) {
    let token = db.login_user(username, password).unwrap().unwrap();
    let context = db.session_context(&token).unwrap().unwrap();
    (
        format!("neoforum_session={token}"),
        context.csrf_token,
        context.user_id,
    )
}

fn update_test_mail_settings(db: &Db, require_email_verification: bool) {
    db.update_mail_settings(
        1,
        &MailSettingsUpdate {
            site_base_url: "http://localhost",
            provider: "smtp",
            from_name: "NeoForum",
            from_email: "forum@example.test",
            reply_to: "",
            smtp_host: "localhost",
            smtp_port: 2525,
            smtp_security: "none",
            smtp_username: "",
            smtp_password: "",
            clear_smtp_password: false,
            api_key: "",
            clear_api_key: false,
            mailgun_domain: "",
            mailgun_region: "us",
            postmark_stream: "",
            require_email_verification,
            send_welcome_email: false,
            send_followed_reply_emails: false,
        },
    )
    .unwrap();
}

#[tokio::test]
async fn full_forum_http_lifecycle_works_end_to_end() {
    let db = Db::open(":memory:").unwrap();
    let fixture_db = db.clone();
    let addr = spawn_app(AppState::new(db)).await;

    // 1. Health check + security headers
    let res = send_http(addr, "GET", "/healthz", None, &[], None).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, "ok");
    assert_eq!(res.header("x-frame-options"), Some("DENY"));
    assert_eq!(res.header("x-content-type-options"), Some("nosniff"));
    let csp = res
        .header("content-security-policy")
        .expect("content security policy");
    assert!(csp.contains("script-src") && csp.contains("https://challenges.cloudflare.com"));
    assert!(csp.contains("frame-src https://challenges.cloudflare.com"));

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
            Some("forum_name=TestForum&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token=wrong"),
        )
        .await;
    assert_eq!(bad_install.status, 403);

    // 5. POST /install with valid CSRF creates admin and issues session cookie
    let auth_cookie = format!("neoforum_auth_csrf={auth_csrf}");
    let install_body = format!(
            "forum_name=TestForum&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token={auth_csrf}"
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

    // Authenticated visitors must not see the login/registration forms again
    // (e.g. a stale /login tab after signing in from another tab).
    let login_with_session = send_http(addr, "GET", "/login", Some(&sess_cookie), &[], None).await;
    assert_eq!(login_with_session.status, 303);
    assert_eq!(login_with_session.header("location"), Some("/"));
    let register_with_session =
        send_http(addr, "GET", "/register", Some(&sess_cookie), &[], None).await;
    assert_eq!(register_with_session.status, 303);
    assert_eq!(register_with_session.header("location"), Some("/"));
    let login_guest = send_http(addr, "GET", "/login", None, &[], None).await;
    assert_eq!(login_guest.status, 200);
    assert!(login_guest.body.contains("name=\"login\""));

    let legacy_guides = send_http(addr, "GET", "/wikipost?page=2", None, &[], None).await;
    assert_eq!(legacy_guides.status, 301);
    assert_eq!(legacy_guides.header("location"), Some("/guides?page=2"));
    let guides = send_http(addr, "GET", "/guides", Some(&sess_cookie), &[], None).await;
    assert_eq!(guides.status, 200);
    assert!(guides.body.contains("Guides"));

    // 6. GET /admin -> extract session CSRF token -> create category
    let admin_page = send_http(addr, "GET", "/admin", Some(&sess_cookie), &[], None).await;
    assert_eq!(admin_page.status, 200);
    let settings_redirect = send_http(
        addr,
        "GET",
        "/admin/settings",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(settings_redirect.status, 303);
    assert_eq!(
        settings_redirect.header("location"),
        Some("/admin/settings/general/identity")
    );
    let settings_legacy = send_http(
        addr,
        "GET",
        "/admin/settings/identity",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(settings_legacy.status, 303);
    assert_eq!(
        settings_legacy.header("location"),
        Some("/admin/settings/general/identity")
    );
    let admin_settings_page = send_http(
        addr,
        "GET",
        "/admin/settings/general/identity",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(admin_settings_page.status, 200);
    assert!(admin_settings_page.body.contains("name=\"forum_name\""));
    assert!(admin_settings_page.body.contains("adm-nav-group"));
    assert!(admin_settings_page
        .body
        .contains("/admin/settings/general/identity"));
    assert!(admin_settings_page.body.contains("id=\"identity\""));
    assert!(!admin_settings_page.body.contains("id=\"marketing\""));
    let admin_policies_page = send_http(
        addr,
        "GET",
        "/admin/settings/general/policies",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(admin_policies_page.status, 200);
    assert!(admin_policies_page.body.contains("name=\"upload_max_kb\""));
    assert!(admin_policies_page
        .body
        .contains("name=\"upload_max_dimension\""));
    assert!(admin_policies_page
        .body
        .contains("name=\"upload_webp_enabled\""));
    assert!(admin_policies_page.body.contains("class=\"adm-card\""));
    assert!(!admin_policies_page.body.contains("adm-acc"));
    assert!(admin_policies_page.body.contains("class=\"adm-card-head\""));

    let sec_turnstile = send_http(
        addr,
        "GET",
        "/admin/settings/security/turnstile",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(sec_turnstile.status, 200);
    assert!(sec_turnstile.body.contains("id=\"turnstile\""));
    assert!(!sec_turnstile.body.contains("id=\"overview\""));

    let mail_logs = send_http(
        addr,
        "GET",
        "/admin/settings/email/logs",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(mail_logs.status, 200);
    assert!(mail_logs.body.contains("id=\"logs\""));
    assert!(!mail_logs.body.contains("id=\"provider\""));

    let sys_diag = send_http(
        addr,
        "GET",
        "/admin/settings/system/diagnostics",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(sys_diag.status, 200);
    assert!(sys_diag.body.contains("id=\"diagnostics\""));
    assert!(!sys_diag.body.contains("id=\"ops\""));
    let csrf = extract_hidden_csrf(&admin_page.body);
    let cat_body = format!("node_type=forum&name=Rust&description=Rust+discussions&subnav_enabled_present=1&subnav_enabled=1&subnav_label=Rust+Talk&subnav_order=5&csrf_token={csrf}");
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
    let thread_body = format!(
        "category_id=1&prefix=News&title=Hello+NeoForum&body=Opening+post+SEO+description+with+image+%21%5Bcover%5D%28%2Fuploads%2Fcover.png%29+%5Blocal%5D%28%2Fforums%2Frust.1%2F%29+%5Babsolute%5D%28http%3A%2F%2Fseo.example.test%2Fforums%2Frust.1%2F%29+%5Bexternal%5D%28https%3A%2F%2Fexternal.example%2Farticle%29&csrf_token={csrf}"
    );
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

    let thread_page = send_http(
        addr,
        "GET",
        &thread_url,
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(thread_page.status, 200);
    assert!(thread_page
        .body
        .contains("<title>Hello NeoForum | TestForum</title>"));
    assert!(thread_page.body.contains("name=\"description\" content=\"Opening post SEO description with image cover local absolute external\""));
    assert!(thread_page
        .body
        .contains("property=\"og:type\" content=\"article\""));
    assert!(thread_page
        .body
        .contains("property=\"og:image\" content=\"http://seo.example.test/uploads/cover.png\""));
    assert!(thread_page
        .body
        .contains("name=\"twitter:card\" content=\"summary_large_image\""));
    assert!(thread_page
        .body
        .contains("href=\"http://seo.example.test/threads/hello-neoforum.1/\""));
    assert!(thread_page.body.contains("fetchpriority=\"high\""));
    assert!(thread_page.body.contains("width=\"640\""));
    assert!(thread_page.body.contains("height=\"360\""));
    assert!(!thread_page
        .body
        .contains("<h2 class=\"mobile-menu-section-label\">"));
    assert!(thread_page
        .body
        .contains("<p class=\"mobile-menu-section-label\">"));
    assert!(thread_page.body.contains("href=\"/forums/rust.1/\""));
    assert!(!thread_page
        .body
        .contains("href=\"/forums/rust.1/\" rel=\"ugc nofollow noopener noreferrer\""));
    assert!(!thread_page.body.contains(
        "href=\"http://seo.example.test/forums/rust.1/\" rel=\"ugc nofollow noopener noreferrer\""
    ));
    assert!(thread_page.body.contains(
        "href=\"https://external.example/article\" rel=\"ugc nofollow noopener noreferrer\""
    ));
    assert!(thread_page.body.contains("rel=\"nofollow\""));
    assert!(thread_page
        .body
        .contains("\"@type\":\"DiscussionForumPosting\""));
    assert!(thread_page.body.contains(
        "\"text\":\"Opening post SEO description with image cover local absolute external\""
    ));
    assert!(thread_page.body.contains("\"dateModified\":"));
    assert!(thread_page.body.contains("\"@type\":\"Comment\""));
    assert!(thread_page
        .body
        .contains("\"text\":\"Edited reply content\""));
    assert!(thread_page
        .body
        .contains("\"interactionType\":\"https://schema.org/LikeAction\""));
    assert!(thread_page.body.contains("\"@type\":\"BreadcrumbList\""));
    let opening = fixture_db
        .get_thread_and_posts(1, false)
        .unwrap()
        .unwrap()
        .1
        .into_iter()
        .find(|post| post.is_first_post)
        .unwrap();
    let posting_schema = json_ld_schema(&thread_page.body, "DiscussionForumPosting").unwrap();
    assert_eq!(posting_schema["text"], opening.body_text);
    assert_eq!(posting_schema["datePublished"], opening.created_at_raw);
    assert_eq!(
        posting_schema["mainEntityOfPage"],
        format!("http://seo.example.test{thread_url}")
    );
    assert_eq!(posting_schema["isPartOf"]["@type"], "WebPage");
    assert!(posting_schema["isPartOf"]["url"]
        .as_str()
        .unwrap()
        .starts_with("http://seo.example.test/forums/"));
    assert_eq!(posting_schema["author"]["name"], "admin");
    assert_eq!(
        posting_schema["author"]["url"],
        "http://seo.example.test/u/admin"
    );
    assert_eq!(
        posting_schema["image"],
        "http://seo.example.test/uploads/cover.png"
    );
    assert_eq!(posting_schema["commentCount"], 1);
    assert_eq!(
        posting_schema["comment"][0]["author"]["url"],
        "http://seo.example.test/u/admin"
    );
    assert!(thread_page
        .body
        .contains("<meta name=\"robots\" content=\"index, follow, max-image-preview:large\" />"));
    assert!(posting_schema["comment"][0]["url"]
        .as_str()
        .unwrap()
        .starts_with(&format!("http://seo.example.test{thread_url}#post-")));
    assert_eq!(
        posting_schema["comment"][0]["@id"],
        posting_schema["comment"][0]["url"]
    );
    assert!(posting_schema["comment"][0]["dateModified"]
        .as_str()
        .is_some_and(|v| !v.is_empty()));

    let sorted_thread_page = send_http(
        addr,
        "GET",
        &format!("{thread_url}?view=reaction_score"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(sorted_thread_page.status, 200);
    assert!(sorted_thread_page
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));

    let out_of_bounds_page = send_http(
        addr,
        "GET",
        &format!("{thread_url}?page=99"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(out_of_bounds_page.status, 200);
    assert!(out_of_bounds_page
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));

    let profile_page = send_http(
        addr,
        "GET",
        "/u/admin",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(profile_page.status, 200);
    assert!(profile_page
        .body
        .contains("<meta name=\"robots\" content=\"index, follow, max-image-preview:large\" />"));
    assert!(profile_page
        .body
        .contains("<meta property=\"og:type\" content=\"profile\" />"));
    let profile_schema = json_ld_schema(&profile_page.body, "ProfilePage").unwrap();
    assert_eq!(profile_schema["url"], "http://seo.example.test/u/admin");
    assert_eq!(profile_schema["mainEntity"]["@type"], "Person");
    assert_eq!(profile_schema["mainEntity"]["name"], "admin");
    assert_eq!(
        profile_schema["mainEntity"]["url"],
        "http://seo.example.test/u/admin"
    );
    assert_eq!(
        profile_schema["mainEntity"]["interactionStatistic"]["interactionType"],
        "https://schema.org/WriteAction"
    );
    assert!(
        profile_schema["mainEntity"]["interactionStatistic"]["userInteractionCount"]
            .as_i64()
            .unwrap()
            >= 2
    );
    assert!(profile_schema["dateCreated"]
        .as_str()
        .is_some_and(|v| !v.is_empty()));
    assert!(json_ld_schema(&profile_page.body, "BreadcrumbList").is_some());

    let quiet_id = fixture_db
        .register_user("quietuser", "quiet@example.test", "strong-pass-quiet")
        .unwrap();
    assert!(quiet_id > 0);
    let quiet_profile_page = send_http(
        addr,
        "GET",
        "/u/quietuser",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(quiet_profile_page.status, 200);
    assert!(quiet_profile_page
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));
    assert!(json_ld_schema(&quiet_profile_page.body, "ProfilePage").is_none());

    let banned_id = fixture_db
        .register_user("bannedposter", "banned@example.test", "strong-pass-banned")
        .unwrap();
    fixture_db
        .create_thread(
            1,
            banned_id,
            "Banned author thread",
            None,
            "Public text",
            false,
        )
        .unwrap();
    assert!(fixture_db
        .set_user_banned(banned_id, 1, true, true)
        .unwrap()
        .is_some());
    let banned_profile_page = send_http(
        addr,
        "GET",
        "/u/bannedposter",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(banned_profile_page.status, 200);
    assert!(banned_profile_page
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));
    assert!(json_ld_schema(&banned_profile_page.body, "ProfilePage").is_none());

    let login_page = send_http(
        addr,
        "GET",
        "/login",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(login_page.status, 200);
    assert!(login_page
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));

    let (zero_reply_id, zero_reply_slug) = fixture_db
        .create_thread(1, 1, "No replies yet", None, "Opening text", false)
        .unwrap();
    let zero_reply_page = send_http(
        addr,
        "GET",
        &format!("/threads/{zero_reply_slug}.{zero_reply_id}/"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    let zero_reply_schema =
        json_ld_schema(&zero_reply_page.body, "DiscussionForumPosting").unwrap();
    assert!(zero_reply_schema.get("comment").is_none());
    assert!(zero_reply_schema.get("commentCount").is_none());
    assert!(zero_reply_schema.get("image").is_none());
    assert!(zero_reply_page.body.contains(
        "<meta property=\"og:image\" content=\"http://seo.example.test/static/img/neoforum-icon.png\" />"
    ));

    let (blank_reply_id, blank_reply_slug) = fixture_db
        .create_thread(
            1,
            1,
            "Textless reply filtering",
            None,
            "Opening text",
            false,
        )
        .unwrap();
    fixture_db.add_reply(blank_reply_id, 1, "").unwrap();
    let blank_reply_page = send_http(
        addr,
        "GET",
        &format!("/threads/{blank_reply_slug}.{blank_reply_id}/"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    let blank_reply_schema =
        json_ld_schema(&blank_reply_page.body, "DiscussionForumPosting").unwrap();
    assert!(blank_reply_schema.get("comment").is_none());
    assert_eq!(blank_reply_schema["commentCount"], 1);

    let (image_only_id, image_only_slug) = fixture_db
        .create_thread(
            1,
            1,
            "Image only opening post",
            None,
            "![](/uploads/opening-only.png)",
            false,
        )
        .unwrap();
    let image_only_page = send_http(
        addr,
        "GET",
        &format!("/threads/{image_only_slug}.{image_only_id}/"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    let image_only_schema =
        json_ld_schema(&image_only_page.body, "DiscussionForumPosting").unwrap();
    assert!(image_only_schema.get("text").is_none());
    assert_eq!(
        image_only_schema["image"],
        "http://seo.example.test/uploads/opening-only.png"
    );

    for index in 0..19 {
        let body = match index {
            0 => "![](/uploads/reply-only.png)".to_string(),
            18 => "Page two visible reply".to_string(),
            _ => format!("Pagination reply {index}"),
        };
        fixture_db.add_reply(1, 1, &body).unwrap();
    }
    let page_one_with_media = send_http(
        addr,
        "GET",
        &thread_url,
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    let page_one_schema =
        json_ld_schema(&page_one_with_media.body, "DiscussionForumPosting").unwrap();
    assert_eq!(page_one_schema["comment"].as_array().unwrap().len(), 19);
    assert!(page_one_schema["comment"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |comment| comment["image"] == "http://seo.example.test/uploads/reply-only.png"
                && comment.get("text").is_none()
        ));

    let hidden_reply_id = fixture_db
        .get_thread_and_posts(1, false)
        .unwrap()
        .unwrap()
        .1
        .into_iter()
        .find(|post| post.post_number == 2)
        .unwrap()
        .id;
    fixture_db
        .set_post_hidden(hidden_reply_id, 1, true)
        .unwrap();
    let hidden_reply_page = send_http(
        addr,
        "GET",
        &thread_url,
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    let hidden_reply_schema =
        json_ld_schema(&hidden_reply_page.body, "DiscussionForumPosting").unwrap();
    assert_eq!(hidden_reply_schema["commentCount"], 19);
    assert!(!hidden_reply_page.body.contains("Edited reply content"));
    fixture_db
        .set_post_hidden(hidden_reply_id, 1, false)
        .unwrap();

    let page_two = send_http(
        addr,
        "GET",
        &format!("{thread_url}?page=2"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(page_two.status, 200);
    assert!(page_two.body.contains(&format!(
        "<link rel=\"canonical\" href=\"http://seo.example.test{thread_url}?page=2\" />"
    )));
    assert!(page_two.body.contains("- Page 2 |"));
    let page_two_schema = json_ld_schema(&page_two.body, "DiscussionForumPosting").unwrap();
    assert_eq!(
        page_two_schema["@id"],
        format!("http://seo.example.test{thread_url}")
    );
    assert_eq!(
        page_two_schema["url"],
        format!("http://seo.example.test{thread_url}")
    );
    assert_eq!(
        page_two_schema["mainEntityOfPage"],
        format!("http://seo.example.test{thread_url}?page=2")
    );
    assert_eq!(page_two_schema["text"], opening.body_text);
    assert_eq!(page_two_schema["author"]["name"], "admin");
    assert_eq!(page_two_schema["datePublished"], opening.created_at_raw);
    assert_eq!(page_two_schema["commentCount"], 20);
    assert_eq!(page_two_schema["comment"].as_array().unwrap().len(), 1);
    assert!(page_two_schema["comment"][0]["url"]
        .as_str()
        .unwrap()
        .starts_with(&format!("http://seo.example.test{thread_url}?page=2#post-")));
    assert_eq!(
        page_two_schema["comment"][0]["text"],
        "Page two visible reply"
    );

    let (hidden_opening_id, hidden_opening_slug) = fixture_db
        .create_thread(
            1,
            1,
            "Hidden opening post schema",
            None,
            "Private hidden opening body",
            false,
        )
        .unwrap();
    let hidden_opening_post_id = fixture_db
        .get_thread_and_posts(hidden_opening_id, false)
        .unwrap()
        .unwrap()
        .1[0]
        .id;
    fixture_db
        .set_post_hidden(hidden_opening_post_id, 1, true)
        .unwrap();
    let hidden_opening_page = send_http(
        addr,
        "GET",
        &format!("/threads/{hidden_opening_slug}.{hidden_opening_id}/"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert!(json_ld_schema(&hidden_opening_page.body, "DiscussionForumPosting").is_none());
    assert!(!hidden_opening_page
        .body
        .contains("Private hidden opening body"));

    let (clean_schema_id, clean_schema_slug) = fixture_db
        .create_thread(
            1,
            1,
            "Screenshot and multi-image schema",
            None,
            "Release notes ![Ekran Resmi 2026-12-12 10.52.14.png](/uploads/shot1.png) and ![architecture diagram](/uploads/shot2.webp)",
            false,
        )
        .unwrap();
    fixture_db
        .add_reply(
            clean_schema_id,
            1,
            "> **admin said:**\n> Release notes quoted\n\nActual reply without quote ![IMG_001.JPG](/uploads/reply1.jpg)",
        )
        .unwrap();
    let clean_schema_page = send_http(
        addr,
        "GET",
        &format!("/threads/{clean_schema_slug}.{clean_schema_id}/"),
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(clean_schema_page.status, 200);
    let clean_posting_schema =
        json_ld_schema(&clean_schema_page.body, "DiscussionForumPosting").unwrap();
    assert_eq!(
        clean_posting_schema["text"],
        "Release notes and architecture diagram"
    );
    assert_eq!(
        clean_posting_schema["image"],
        serde_json::json!([
            "http://seo.example.test/uploads/shot1.png",
            "http://seo.example.test/uploads/shot2.webp"
        ])
    );
    assert_eq!(
        clean_posting_schema["comment"][0]["text"],
        "Actual reply without quote"
    );
    assert_eq!(
        clean_posting_schema["comment"][0]["image"],
        "http://seo.example.test/uploads/reply1.jpg"
    );
    assert!(clean_schema_page.body.contains(
        "<link rel=\"alternate\" type=\"application/rss+xml\" title=\"TestForum\" href=\"/rss.xml\" />"
    ));

    let robots = send_http(
        addr,
        "GET",
        "/robots.txt",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(robots.status, 200);
    assert!(robots
        .header("content-type")
        .unwrap_or_default()
        .contains("text/plain"));
    assert!(robots.body.contains("User-agent: *"));
    assert!(robots.body.contains("Disallow: /admin"));
    assert!(robots.body.contains("Disallow: /search"));
    assert!(!robots.body.contains("Disallow: /login"));
    assert!(!robots.body.contains("?view="));
    assert!(robots
        .body
        .contains("Sitemap: http://seo.example.test/sitemap.xml"));

    let rss = send_http(
        addr,
        "GET",
        "/rss.xml",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(rss.status, 200);
    assert!(rss
        .header("content-type")
        .unwrap_or_default()
        .contains("application/rss+xml"));
    assert!(rss.body.contains("<rss version=\"2.0\""));
    assert!(rss
        .body
        .contains("href=\"http://seo.example.test/rss.xml\" rel=\"self\""));
    assert!(rss
        .body
        .contains("<title>Screenshot and multi-image schema</title>"));
    assert!(rss.body.contains("<dc:creator>admin</dc:creator>"));
    assert!(!rss.body.contains("Ekran Resmi"));
    assert!(!rss.body.contains("Private hidden opening body"));

    let forums_page = send_http(
        addr,
        "GET",
        "/forums",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(forums_page.status, 200);
    assert!(forums_page
        .body
        .contains("href=\"http://seo.example.test/forums\""));
    assert!(forums_page
        .body
        .contains("property=\"og:type\" content=\"website\""));
    assert!(forums_page.body.contains("name=\"twitter:title\""));
    assert!(forums_page.body.contains("\"@type\":\"BreadcrumbList\""));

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
        "/admin/settings/moderation/trash",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(admin_mod.status, 200);
    assert!(admin_mod.body.contains("id=\"trash\""));
    assert!(!admin_mod.body.contains("id=\"audit-log\""));

    let admin_audit = send_http(
        addr,
        "GET",
        "/admin/settings/moderation/audit",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(admin_audit.status, 200);
    assert!(admin_audit.body.contains("id=\"audit-log\""));
    assert!(!admin_audit.body.contains("id=\"trash\""));

    let acct = send_http(addr, "GET", "/account", Some(&sess_cookie), &[], None).await;
    assert_eq!(acct.status, 200);

    for n in 2..=26 {
        fixture_db
            .create_thread(
                1,
                1,
                &format!("Pagination fixture {n}"),
                None,
                "Fixture content",
                false,
            )
            .unwrap();
    }

    let homepage_page2 = send_http(
        addr,
        "GET",
        "/?page=2",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(homepage_page2.status, 200);
    assert!(homepage_page2
        .body
        .contains("href=\"http://seo.example.test/?page=2\""));
    assert!(homepage_page2
        .body
        .contains("property=\"og:url\" content=\"http://seo.example.test/?page=2\""));
    assert!(homepage_page2.body.contains("\"@type\":\"WebSite\""));
    assert!(homepage_page2.body.contains("\"@type\":\"SearchAction\""));
    assert!(homepage_page2
        .body
        .contains("http://seo.example.test/search?q={search_term_string}"));

    let category_page2 = send_http(
        addr,
        "GET",
        "/forums/rust.1/?page=2",
        None,
        &[("Host", "seo.example.test")],
        None,
    )
    .await;
    assert_eq!(category_page2.status, 200);
    assert!(category_page2
        .body
        .contains("href=\"http://seo.example.test/forums/rust.1/?page=2\""));
    assert!(category_page2.body.contains("\"@type\":\"BreadcrumbList\""));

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

    let email_page = send_http(addr, "GET", "/admin/email", Some(&sess_cookie), &[], None).await;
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

    // 12. Public auth routes use populated forum chrome and render cleanly
    let login = send_http(addr, "GET", "/login", None, &[], None).await;
    assert_eq!(login.status, 200);
    assert!(login
        .body
        .contains("class=\"forum-auth-heading\">Log in</h1>"));
    assert!(login.body.contains(">Rust Talk</a>"));
    assert!(!login.body.contains("class=\"account-icon-link\""));
    assert!(login.body.contains("name=\"remember_me\""));

    let register = send_http(addr, "GET", "/register", None, &[], None).await;
    assert_eq!(register.status, 200);
    assert!(register
        .body
        .contains("class=\"forum-auth-heading\">Register</h1>"));
    assert!(register.body.contains(">Rust Talk</a>"));
    assert!(!register.body.contains("cf-turnstile"));

    // Public recovery pages keep one-time tokens out of request URLs and require POST actions.
    let fp = send_http(addr, "GET", "/forgot-password", None, &[], None).await;
    assert_eq!(fp.status, 200);
    assert!(fp.body.contains("Send reset link"));
    assert!(fp.body.contains(">Rust Talk</a>"));

    let reset = send_http(addr, "GET", "/reset-password", None, &[], None).await;
    assert_eq!(reset.status, 200);
    assert!(reset.body.contains("action=\"/reset-password\""));
    assert!(reset.body.contains("data-auth-token"));
    assert!(!reset.body.contains("/reset-password/"));
    assert_eq!(reset.header("cache-control"), Some("no-store"));

    let verify = send_http(addr, "GET", "/verify-email", None, &[], None).await;
    assert_eq!(verify.status, 200);
    assert!(verify.body.contains("Confirm that you want to verify"));
    assert!(verify.body.contains("action=\"/verify-email\""));
    assert!(!verify.body.contains("invalid or has expired"));
    assert_eq!(verify.header("referrer-policy"), Some("no-referrer"));

    let csrf = verify
        .cookie("neoforum_auth_csrf")
        .expect("pre-auth csrf cookie");
    let invalid_verify = send_http(
        addr,
        "POST",
        "/verify-email",
        Some(&format!("neoforum_auth_csrf={csrf}")),
        &[],
        Some(&format!("csrf_token={csrf}&token=invalid")),
    )
    .await;
    assert_eq!(invalid_verify.status, 200);
    assert!(invalid_verify.body.contains("invalid or has expired"));
}

#[tokio::test]
async fn authentication_tokens_stay_out_of_paths_and_get_is_read_only() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin(
        "admin",
        "admin@example.test",
        "Hawk-River-Lantern-Quartz!37",
    )
    .unwrap();
    let user_id = db
        .register_user(
            "member",
            "member@example.test",
            "Hawk-River-Lantern-Quartz!37",
        )
        .unwrap();
    let verification_token = db.create_auth_token(user_id, "email_verify", 1440).unwrap();
    let reset_token = db.create_auth_token(user_id, "password_reset", 30).unwrap();
    let addr = spawn_app(AppState::new(db.clone())).await;

    let legacy_verify = send_http(
        addr,
        "GET",
        &format!("/verify-email/{verification_token}"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(legacy_verify.status, 404);
    assert!(legacy_verify.header("location").is_none());
    assert!(!legacy_verify.body.contains(&verification_token));
    assert!(db
        .peek_valid_auth_token(&verification_token, "email_verify")
        .unwrap()
        .is_some());

    let verify_page = send_http(addr, "GET", "/verify-email", None, &[], None).await;
    assert_eq!(verify_page.status, 200);
    assert!(!verify_page.body.contains(&verification_token));
    assert!(db
        .peek_valid_auth_token(&verification_token, "email_verify")
        .unwrap()
        .is_some());
    let verify_csrf = verify_page
        .cookie("neoforum_auth_csrf")
        .expect("verification csrf cookie");
    let verify_result = send_http(
        addr,
        "POST",
        "/verify-email",
        Some(&format!("neoforum_auth_csrf={verify_csrf}")),
        &[],
        Some(&format!(
            "csrf_token={verify_csrf}&token={verification_token}"
        )),
    )
    .await;
    assert_eq!(verify_result.status, 200);
    assert!(verify_result.body.contains("member"));
    assert!(db
        .peek_valid_auth_token(&verification_token, "email_verify")
        .unwrap()
        .is_none());

    let reset_page = send_http(addr, "GET", "/reset-password", None, &[], None).await;
    assert_eq!(reset_page.status, 200);
    assert!(!reset_page.body.contains(&reset_token));
    assert!(db
        .peek_valid_auth_token(&reset_token, "password_reset")
        .unwrap()
        .is_some());

    let legacy_reset = send_http(
        addr,
        "GET",
        &format!("/reset-password/{reset_token}"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(legacy_reset.status, 404);
    assert!(legacy_reset.header("location").is_none());
    assert!(!legacy_reset.body.contains(&reset_token));
    assert!(db
        .peek_valid_auth_token(&reset_token, "password_reset")
        .unwrap()
        .is_some());

    let reset_csrf = reset_page
        .cookie("neoforum_auth_csrf")
        .expect("reset csrf cookie");
    let reset_result = send_http(
        addr,
        "POST",
        "/reset-password",
        Some(&format!("neoforum_auth_csrf={reset_csrf}")),
        &[],
        Some(&format!(
            "csrf_token={reset_csrf}&token={reset_token}&new_password=Hawk-River-Lantern-Quartz%2137&confirm_password=Hawk-River-Lantern-Quartz%2137"
        )),
    )
    .await;
    assert_eq!(reset_result.status, 303);
    assert_eq!(
        reset_result.header("location"),
        Some("/login?notice=password_reset")
    );
    assert!(db
        .peek_valid_auth_token(&reset_token, "password_reset")
        .unwrap()
        .is_none());
    assert!(db
        .login_user("member", "Hawk-River-Lantern-Quartz!37")
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn csp_nonce_matches_json_ld_and_script_policy_blocks_inline_code() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin(
        "admin",
        "admin@example.test",
        "Hawk-River-Lantern-Quartz!37",
    )
    .unwrap();
    let category_id = create_test_forum(&db, "General", "everyone", "everyone");
    let (thread_id, slug) = db
        .create_thread(
            category_id,
            1,
            "CSP nonce verification",
            None,
            "A thread for checking JSON-LD script nonces.",
            false,
        )
        .unwrap();
    let addr = spawn_app(AppState::new(db)).await;
    let page = send_http(
        addr,
        "GET",
        &format!("/threads/{slug}.{thread_id}/"),
        None,
        &[],
        None,
    )
    .await;

    assert_eq!(page.status, 200);
    let csp = page.header("content-security-policy").unwrap();
    let script_src = csp
        .split(';')
        .find(|directive| directive.trim_start().starts_with("script-src "))
        .expect("script-src CSP directive");
    assert!(script_src.contains("'nonce-"));
    assert!(!script_src.contains("unsafe-inline"));
    assert!(csp.contains("object-src 'none'"));
    assert!(csp.contains("base-uri 'none'"));
    let nonce = script_src
        .split("'nonce-")
        .nth(1)
        .and_then(|value| value.split('\'').next())
        .expect("CSP nonce value");
    assert!(page.body.contains("application/ld+json"));
    assert!(page.body.contains(&format!("nonce=\"{nonce}\"")));
    assert!(!page.body.contains("onclick="));
    assert!(!page.body.contains("onsubmit="));
}

#[tokio::test]
async fn subpath_mounting_redirects_assets_and_sitemap_work() {
    let db = Db::open(":memory:").unwrap();
    let fixture_db = db.clone();
    let addr = spawn_app(AppState::new(db).with_base_path("/social")).await;

    // Health check & static CSS under /social
    let health = send_http(addr, "GET", "/social/healthz", None, &[], None).await;
    assert_eq!(health.status, 200);
    assert_eq!(health.body, "ok");

    let css = send_http(addr, "GET", "/social/static/css/forum.css", None, &[], None).await;
    assert_eq!(css.status, 200);

    // Uninstalled /social redirects to /social/install
    let root_uninstalled = send_http(addr, "GET", "/social", None, &[], None).await;
    assert_eq!(root_uninstalled.status, 303);
    assert_eq!(root_uninstalled.header("location"), Some("/social/install"));

    // /social/install redirects to language-tagged URL under /social
    let install_redir = send_http(addr, "GET", "/social/install", None, &[], None).await;
    assert_eq!(install_redir.status, 303);
    assert_eq!(
        install_redir.header("location"),
        Some("/social/install?lang=en")
    );

    let install_page = send_http(addr, "GET", "/social/install?lang=en", None, &[], None).await;
    assert_eq!(install_page.status, 200);
    assert!(install_page.body.contains("action=\"/social/install\""));
    assert!(install_page
        .body
        .contains("href=\"/social/static/css/auth.css\""));
    let pre_csrf = install_page.cookie("neoforum_auth_csrf").unwrap();

    // Complete setup under /social/install with scoped cookie
    let setup_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token={pre_csrf}"
    );
    let setup_res = send_http(
        addr,
        "POST",
        "/social/install",
        Some(&format!("neoforum_auth_csrf={pre_csrf}")),
        &[],
        Some(&setup_body),
    )
    .await;
    assert_eq!(setup_res.status, 303);
    assert_eq!(setup_res.header("location"), Some("/social/admin"));
    let sess_cookie = format!(
        "neoforum_session={}",
        setup_res.cookie("neoforum_session").unwrap()
    );
    let set_cookie_hdr = setup_res
        .headers
        .iter()
        .find(|(k, v)| k.eq_ignore_ascii_case("set-cookie") && v.starts_with("neoforum_session="))
        .map(|(_, v)| v.as_str())
        .unwrap();
    assert!(set_cookie_hdr.contains("Path=/social"));

    let default_home = send_http(addr, "GET", "/social/", Some(&sess_cookie), &[], None).await;
    let guest_home = send_http(addr, "GET", "/social/", None, &[], None).await;
    assert!(!guest_home.body.contains("mobile-menu-social-footer"));
    assert!(default_home.body.contains("id=\"mobile-menu-close\""));
    assert!(default_home
        .body
        .contains("class=\"mobile-menu-drawer-monogram\""));
    assert!(default_home
        .body
        .contains("class=\"mobile-menu-drawer-title\">NeoTiler Community</span>"));
    let default_mobile_primary_nav = default_home
        .body
        .split("<nav class=\"mobile-primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("mobile primary navigation is rendered");
    assert!(!default_mobile_primary_nav.contains("getneotiler.com"));
    let primary_nav = default_home
        .body
        .split("<nav class=\"primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("primary navigation is rendered");
    let guest_primary_nav = guest_home
        .body
        .split("<nav class=\"primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("guest primary navigation is rendered");
    assert_eq!(primary_nav, guest_primary_nav);
    let expected_site_links = [
        ("/social/", "Home"),
        ("/social/popular", "Top"),
        ("/social/guides", "Guides"),
    ];
    assert!(!primary_nav.contains("getneotiler.com"));
    let mut previous_position = 0;
    for (path, label) in expected_site_links {
        let needle = format!("href=\"{path}\"");
        let position = primary_nav
            .find(&needle)
            .expect("default site navigation link");
        assert!(
            position >= previous_position,
            "site navigation links keep their order"
        );
        previous_position = position;
        assert!(primary_nav[position..].contains(label));
        assert!(guest_primary_nav.contains(&needle));
    }
    assert!(!primary_nav.contains("/social/trending"));
    assert!(!primary_nav.contains("/social/new-posts"));
    let feed_tabs = default_home
        .body
        .split("class=\"nf-tabs\"")
        .nth(1)
        .and_then(|html| html.split("</div>").next())
        .expect("in-page feed tabs are rendered separately");
    for (path, label) in [
        ("/social/trending", "Trending"),
        ("/social/forums", "Forums"),
        ("/social/new-posts", "Latest"),
        ("/social/unanswered", "Unanswered"),
        ("/social/popular", "Top"),
        ("/social/guides", "Guides"),
    ] {
        assert!(feed_tabs.contains(&format!("href=\"{path}\"")));
        assert!(feed_tabs.contains(label));
    }
    assert!(default_home
        .body
        .contains("href=\"/social/u/admin\" class=\"header-profile-link\">"));
    assert!(!default_home
        .body
        .contains("<details class=\"account-menu\">"));
    assert!(!default_home.body.contains("class=\"account-menu-panel\""));

    let profile_page = send_http(
        addr,
        "GET",
        "/social/u/admin",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(profile_page.status, 200);
    for path in [
        "/social/account",
        "/social/account/security",
        "/social/bookmarks",
        "/social/followed",
        "/social/notifications",
    ] {
        assert!(profile_page.body.contains(&format!("href=\"{path}\"")));
    }
    assert!(!profile_page.body.contains("href=\"/social/u/admin#posts\""));

    let followed_page = send_http(
        addr,
        "GET",
        "/social/followed",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(followed_page.status, 200);
    assert!(followed_page
        .body
        .contains("href=\"/social/u/admin\">admin</a>"));
    assert!(followed_page
        .body
        .contains("href=\"/social/followed\" class=\"profile-hub-link is-active\""));
    assert!(followed_page
        .body
        .contains("class=\"profile-hub-scroll-wrap\""));
    assert!(followed_page.body.contains("id=\"account-nav-left\""));
    assert!(followed_page.body.contains("id=\"account-nav-right\""));
    assert!(followed_page.body.contains("id=\"account-nav-links\""));
    assert!(followed_page.body.contains("class=\"profile-logout-form\""));
    let secondary_nav = default_home
        .body
        .split("<nav class=\"sub-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("category shortcut bar is rendered");
    assert!(!secondary_nav.contains("/social/bookmarks"));
    assert!(!secondary_nav.contains("/social/followed"));
    assert!(secondary_nav.contains("action=\"/social/forums/read\""));
    let (category_links, mark_read_form) = secondary_nav
        .split_once("<form method=\"post\"")
        .expect("mark-all-read form follows the category links");
    assert!(!category_links.contains("<form"));
    assert!(!mark_read_form.contains("<a href=\""));
    assert!(mark_read_form.contains("Mark all read"));

    let guest_secondary_nav = guest_home
        .body
        .split("<nav class=\"sub-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("guest category shortcut bar is rendered");
    assert!(!guest_secondary_nav.contains("/social/forums/read"));

    let settings_redirect = send_http(
        addr,
        "GET",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(settings_redirect.status, 303);
    assert_eq!(
        settings_redirect.header("location"),
        Some("/social/admin/settings/general/identity")
    );
    let settings_page = send_http(
        addr,
        "GET",
        "/social/admin/settings/general/navigation",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(settings_page.status, 200);
    assert!(settings_page.body.contains("Site navigation"));
    assert!(settings_page.body.contains("social_website_url"));
    let settings_csrf = extract_hidden_csrf(&settings_page.body);
    let social_only_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&social_website_url=https%3A%2F%2Fcommunity.example%2Fhome&social_x_url=&social_youtube_url=&social_github_url=&social_discord_url=&csrf_token={settings_csrf}"
    );
    let social_only_saved = send_http(
        addr,
        "POST",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        Some(&social_only_body),
    )
    .await;
    assert_eq!(social_only_saved.status, 303);
    let social_only_home = send_http(addr, "GET", "/social/", Some(&sess_cookie), &[], None).await;
    assert!(social_only_home
        .body
        .contains("class=\"mobile-menu-social-footer\""));
    let social_only_mobile_nav = social_only_home
        .body
        .split("<nav class=\"mobile-primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("mobile primary navigation is rendered after saving site settings");
    assert!(!social_only_mobile_nav.contains("getneotiler.com"));
    let settings_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&homepage_content=forums&nav_show_trending_present=1&nav_show_forums_present=1&custom_nav_links_present=1&custom_nav_label_0=Docs&custom_nav_url_0=https%3A%2F%2Fexample.com%2Fdocs&custom_nav_new_tab_0=1&custom_nav_label_1=About&custom_nav_url_1=%2Fabout&social_website_url=https%3A%2F%2Fcommunity.example%2Fhome&social_x_url=https%3A%2F%2Fsocial.example%2Fforum&social_youtube_url=&social_github_url=&social_discord_url=&csrf_token={settings_csrf}"
    );
    let settings_saved = send_http(
        addr,
        "POST",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        Some(&settings_body),
    )
    .await;
    assert_eq!(settings_saved.status, 303);
    let configured_home = send_http(addr, "GET", "/social/", Some(&sess_cookie), &[], None).await;
    assert!(configured_home
        .body
        .contains("class=\"mobile-menu-social-footer\""));
    assert!(configured_home
        .body
        .contains("href=\"https://community.example/home\""));
    assert!(configured_home.body.contains("data-kind=\"x\""));
    assert!(!configured_home.body.contains("data-kind=\"youtube\""));
    let configured_mobile_primary_nav = configured_home
        .body
        .split("<nav class=\"mobile-primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("configured mobile primary navigation is rendered");
    assert!(configured_mobile_primary_nav.contains("https://example.com/docs"));
    assert!(configured_mobile_primary_nav.contains("mobile-custom-nav-link"));
    assert!(configured_home
        .body
        .contains("href=\"/social/\" class=\"is-active\">Home</a>"));
    assert!(!configured_home.body.contains("href=\"/social/trending\""));
    assert!(configured_home
        .body
        .contains("target=\"_blank\" rel=\"noopener noreferrer\">Docs</a>"));
    assert!(configured_home.body.contains("href=\"/social/about\""));
    assert!(configured_home.body.contains(">About</a>"));
    let configured_tabs = configured_home
        .body
        .split("class=\"nf-tabs\"")
        .nth(1)
        .and_then(|html| html.split("</div>").next())
        .expect("feed tabs remain separate after site navigation changes");
    assert!(
        configured_tabs.contains("href=\"/social/forums\" class=\"nf-tab is-active\">Forums</a>")
    );

    let invalid_social_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&social_website_url=javascript%3Aalert%281%29&csrf_token={settings_csrf}"
    );
    let invalid_social = send_http(
        addr,
        "POST",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        Some(&invalid_social_body),
    )
    .await;
    assert_eq!(invalid_social.status, 303);
    assert_eq!(
        invalid_social.header("location"),
        Some("/social/admin/settings/general/identity?err=invalid_social_links")
    );
    let invalid_social_notice = send_http(
        addr,
        "GET",
        "/social/admin/settings/general/identity?err=invalid_social_links",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert!(invalid_social_notice
        .body
        .contains("Social links must be valid http:// or https:// URLs"));

    // Restore the test site's default homepage before its later pagination checks.
    let restore_home = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&homepage_content=latest&nav_show_trending_present=1&nav_show_forums_present=1&custom_nav_links_present=1&csrf_token={settings_csrf}"
    );
    let restored_settings = send_http(
        addr,
        "POST",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        Some(&restore_home),
    )
    .await;
    assert_eq!(restored_settings.status, 303);

    let hidden_view = send_http(
        addr,
        "GET",
        "/social/trending",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(
        hidden_view.status, 200,
        "hidden tabs keep their route available"
    );
    assert!(!hidden_view.body.contains("href=\"/social/trending\""));
    let hidden_forums =
        send_http(addr, "GET", "/social/forums", Some(&sess_cookie), &[], None).await;
    assert_eq!(hidden_forums.status, 200);
    let primary_nav = hidden_forums
        .body
        .split("<nav class=\"primary-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("primary navigation is rendered");
    assert!(!primary_nav.contains("href=\"/social/forums\""));
    let page_tabs = hidden_forums
        .body
        .split("class=\"nf-tabs\"")
        .nth(1)
        .and_then(|html| html.split("</div>").next())
        .expect("page tabs are rendered");
    assert!(!page_tabs.contains("href=\"/social/forums\""));

    let invalid_nav_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&custom_nav_links_present=1&custom_nav_label_0=Unsafe&custom_nav_url_0=javascript%3Aalert%281%29&csrf_token={settings_csrf}"
    );
    let invalid_nav = send_http(
        addr,
        "POST",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        Some(&invalid_nav_body),
    )
    .await;
    assert_eq!(invalid_nav.status, 303);
    assert_eq!(
        invalid_nav.header("location"),
        Some("/social/admin/settings/general/identity?err=invalid_navigation")
    );
    let invalid_notice = send_http(
        addr,
        "GET",
        "/social/admin/settings/general/identity?err=invalid_navigation",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert!(invalid_notice
        .body
        .contains("valid http://, https://, or site-relative URL"));

    let legacy_guides = send_http(addr, "GET", "/social/wikipost?page=3", None, &[], None).await;
    assert_eq!(legacy_guides.status, 301);
    assert_eq!(
        legacy_guides.header("location"),
        Some("/social/guides?page=3")
    );
    let guides = send_http(addr, "GET", "/social/guides", Some(&sess_cookie), &[], None).await;
    assert_eq!(guides.status, 200);
    assert!(guides.body.contains("Guides"));

    // Create board & thread under /social (both /social and /social/ respond 200)
    let home_no_slash = send_http(addr, "GET", "/social", None, &[], None).await;
    assert_eq!(home_no_slash.status, 200);
    let home = send_http(addr, "GET", "/social/", Some(&sess_cookie), &[], None).await;
    assert_eq!(home.status, 200);
    let admin_page = send_http(addr, "GET", "/social/admin", Some(&sess_cookie), &[], None).await;
    assert_eq!(admin_page.status, 200);
    let csrf = extract_hidden_csrf(&admin_page.body);

    let cat_body = format!("node_type=forum&name=Apple+Silicon&description=M-series+Macs&subnav_enabled_present=1&subnav_enabled=1&subnav_label=Apple+Silicon&subnav_order=10&csrf_token={csrf}");
    let cat_res = send_http(
        addr,
        "POST",
        "/social/admin/categories",
        Some(&sess_cookie),
        &[],
        Some(&cat_body),
    )
    .await;
    assert_eq!(cat_res.status, 303);
    assert_eq!(
        cat_res.header("location"),
        Some("/social/admin/forums?notice=category_created")
    );

    let category = send_http(
        addr,
        "GET",
        "/social/forums/apple-silicon.1/",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(category.status, 200);
    assert!(category.body.contains(
        "href=\"/social/forums/apple-silicon.1/\" class=\"is-active\">Apple Silicon</a>"
    ));

    let thread_body = format!(
        "category_id=1&prefix=Mac&title=M4+MacBook+Pro+Notes&body=Subpath+post+content&csrf_token={csrf}"
    );
    let thread_res = send_http(
        addr,
        "POST",
        "/social/new",
        Some(&sess_cookie),
        &[],
        Some(&thread_body),
    )
    .await;
    assert_eq!(thread_res.status, 303);
    assert_eq!(
        thread_res.header("location"),
        Some("/social/threads/m4-macbook-pro-notes.1/")
    );
    for n in 2..=26 {
        fixture_db
            .create_thread(
                1,
                1,
                &format!("Subpath pagination fixture {n}"),
                None,
                "Fixture content",
                false,
            )
            .unwrap();
    }

    let homepage_page2 = send_http(
        addr,
        "GET",
        "/social/?page=2",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(homepage_page2.status, 200);
    assert!(homepage_page2
        .body
        .contains("href=\"http://getneotiler.com/social/?page=2\""));
    assert!(homepage_page2
        .body
        .contains("http://getneotiler.com/social/search?q={search_term_string}"));

    let category_page2 = send_http(
        addr,
        "GET",
        "/social/forums/apple-silicon.1/?page=2",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(category_page2.status, 200);
    assert!(category_page2
        .body
        .contains("href=\"http://getneotiler.com/social/forums/apple-silicon.1/?page=2\""));
    assert!(category_page2.body.contains("\"@type\":\"BreadcrumbList\""));

    // Check rendered links, canonical URL, legacy /social/d/1-... redirect, and /social/sitemap.xml
    let thread_page = send_http(
        addr,
        "GET",
        "/social/threads/m4-macbook-pro-notes.1/",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(thread_page.status, 200);
    assert!(thread_page
        .body
        .contains("href=\"http://getneotiler.com/social/threads/m4-macbook-pro-notes.1/\""));
    assert!(thread_page.body.contains(
        "href=\"/social/forums/apple-silicon.1/\" class=\"is-active\">Apple Silicon</a>"
    ));
    assert!(thread_page.body.contains("property=\"og:url\" content=\"http://getneotiler.com/social/threads/m4-macbook-pro-notes.1/\""));
    assert!(thread_page.body.contains("href=\"/social/forums\""));
    let subpath_posting_schema =
        json_ld_schema(&thread_page.body, "DiscussionForumPosting").unwrap();
    assert_eq!(
        subpath_posting_schema["author"]["url"],
        "http://getneotiler.com/social/u/admin"
    );
    assert!(subpath_posting_schema.get("image").is_none());
    assert!(thread_page.body.contains(
        "<meta property=\"og:image\" content=\"http://getneotiler.com/social/static/img/neoforum-icon.png\" />"
    ));

    let legacy = send_http(addr, "GET", "/social/d/1-old-title", None, &[], None).await;
    assert_eq!(legacy.status, 308);
    assert_eq!(
        legacy.header("location"),
        Some("/social/threads/m4-macbook-pro-notes.1/")
    );

    let sitemap = send_http(
        addr,
        "GET",
        "/social/sitemap.xml",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(sitemap.status, 200);
    assert!(sitemap
        .body
        .contains("<loc>http://getneotiler.com/social/threads/m4-macbook-pro-notes.1/</loc>"));
    assert!(sitemap
        .body
        .contains("<loc>http://getneotiler.com/social/forums/apple-silicon.1/</loc>"));
    assert!(sitemap.body.contains("Z</lastmod>"));
    assert!(!sitemap.body.contains("<changefreq>"));
    assert!(!sitemap.body.contains("<priority>"));

    // Even when site_base_url is configured as the origin without the subpath,
    // sitemap.xml, robots.txt, and rss.xml must preserve /social consistently.
    fixture_db
        .update_mail_settings(
            1,
            &MailSettingsUpdate {
                site_base_url: "https://getneotiler.com",
                provider: "smtp",
                from_name: "NeoForum",
                from_email: "forum@getneotiler.com",
                reply_to: "",
                smtp_host: "",
                smtp_port: 587,
                smtp_security: "starttls",
                smtp_username: "",
                smtp_password: "",
                clear_smtp_password: false,
                api_key: "",
                clear_api_key: false,
                mailgun_domain: "",
                mailgun_region: "us",
                postmark_stream: "",
                require_email_verification: false,
                send_welcome_email: false,
                send_followed_reply_emails: false,
            },
        )
        .unwrap();
    let sitemap_origin_cfg = send_http(
        addr,
        "GET",
        "/social/sitemap.xml",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(sitemap_origin_cfg.status, 200);
    assert!(sitemap_origin_cfg
        .body
        .contains("<loc>https://getneotiler.com/social/threads/m4-macbook-pro-notes.1/</loc>"));

    let subpath_robots = send_http(
        addr,
        "GET",
        "/social/robots.txt",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(subpath_robots.status, 200);
    assert!(subpath_robots.body.contains("Allow: /social/"));
    assert!(subpath_robots.body.contains("Disallow: /social/admin"));
    assert!(subpath_robots
        .body
        .contains("Sitemap: https://getneotiler.com/social/sitemap.xml"));

    let subpath_rss = send_http(
        addr,
        "GET",
        "/social/rss.xml",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(subpath_rss.status, 200);
    assert!(subpath_rss
        .body
        .contains("href=\"https://getneotiler.com/social/rss.xml\" rel=\"self\""));
    assert!(subpath_rss
        .body
        .contains("<link>https://getneotiler.com/social/threads/m4-macbook-pro-notes.1/</link>"));

    let fallback_404 = send_http(
        addr,
        "GET",
        "/social/u",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(fallback_404.status, 404);
    assert!(fallback_404
        .body
        .contains("<meta name=\"robots\" content=\"noindex, nofollow\" />"));
    assert!(fallback_404.body.contains("Page not found"));
    assert!(fallback_404.body.contains("href=\"/social/\""));
    assert!(fallback_404.body.contains("href=\"/social/forums\""));

    let missing_user_404 = send_http(
        addr,
        "GET",
        "/social/u/does-not-exist",
        None,
        &[("Host", "getneotiler.com")],
        None,
    )
    .await;
    assert_eq!(missing_user_404.status, 404);
    assert!(missing_user_404.body.contains("Member not found."));
    assert!(missing_user_404.body.contains("href=\"/social/\""));
}

#[tokio::test]
async fn guests_and_non_writers_do_not_see_thread_creation_controls() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let staff_forum = create_test_forum(&db, "Staff Only", "staff", "members");
    let member_id = db
        .register_user("reader", "reader@example.test", "strong-pass-5678")
        .unwrap();
    let (member_cookie, member_csrf, _) = login_session(&db, "reader", "strong-pass-5678");
    let category = db.get_category_by_id(staff_forum).unwrap().unwrap();
    let addr = spawn_app(AppState::new(db)).await;

    let guest_forums = send_http(addr, "GET", "/forums", None, &[], None).await;
    assert_eq!(guest_forums.status, 200);
    assert!(!guest_forums.body.contains("href=\"/new\""));
    let guest_home = send_http(addr, "GET", "/", None, &[], None).await;
    assert_eq!(guest_home.status, 200);
    assert!(!guest_home.body.contains("href=\"/new\""));
    let guest_new = send_http(addr, "GET", "/new", None, &[], None).await;
    assert_eq!(guest_new.status, 303);
    assert_eq!(guest_new.header("location"), Some("/login"));

    let member_forums = send_http(addr, "GET", "/forums", Some(&member_cookie), &[], None).await;
    assert_eq!(member_forums.status, 200);
    assert!(!member_forums.body.contains("href=\"/new\""));
    let member_home = send_http(addr, "GET", "/", Some(&member_cookie), &[], None).await;
    assert_eq!(member_home.status, 200);
    assert!(!member_home.body.contains("href=\"/new\""));
    let member_category = send_http(
        addr,
        "GET",
        &format!("/forums/{}.{}/", category.slug, staff_forum),
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(member_category.status, 200);
    assert!(!member_category
        .body
        .contains(&format!("href=\"/new?cat={staff_forum}\"")));
    let member_new = send_http(addr, "GET", "/new", Some(&member_cookie), &[], None).await;
    assert_eq!(member_new.status, 200);
    assert!(!member_new.body.contains("action=\"/new\""));
    assert!(!member_new.body.contains("href=\"/new\""));
    let denied_thread = send_http(
        addr,
        "POST",
        "/new",
        Some(&member_cookie),
        &[],
        Some(&format!("category_id={staff_forum}&title=Denied+thread&body=Denied+body&csrf_token={member_csrf}")),
    )
    .await;
    assert_eq!(denied_thread.status, 403);
    assert_ne!(member_id, 1);
}

#[tokio::test]
async fn post_controls_follow_login_reply_and_hidden_post_permissions() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let general = create_test_forum(&db, "General", "members", "members");
    let no_replies = create_test_forum(&db, "Read Only Replies", "members", "staff");
    let (thread_id, slug) = db
        .create_thread(
            general,
            1,
            "Permission thread",
            None,
            "Opening content",
            false,
        )
        .unwrap();
    let reply = db.add_reply(thread_id, 1, "Hidden reply content").unwrap();
    db.set_post_hidden(reply.id, 1, true).unwrap();
    let (closed_id, closed_slug) = db
        .create_thread(
            no_replies,
            1,
            "Reply closed",
            None,
            "No replies allowed",
            false,
        )
        .unwrap();
    db.register_user("member", "member@example.test", "strong-pass-5678")
        .unwrap();
    let moderator_id = db
        .register_user("moderator", "moderator@example.test", "strong-pass-9012")
        .unwrap();
    db.set_user_moderator(moderator_id, 1, true).unwrap();
    let (member_cookie, member_csrf, _) = login_session(&db, "member", "strong-pass-5678");
    let (moderator_cookie, moderator_csrf, _) = login_session(&db, "moderator", "strong-pass-9012");
    let (_, posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    let opening_post_id = posts[0].id;
    let thread_path = format!("/threads/{slug}.{thread_id}/");
    let addr = spawn_app(AppState::new(db.clone())).await;

    let guest_thread = send_http(addr, "GET", &thread_path, None, &[], None).await;
    assert_eq!(guest_thread.status, 200);
    assert!(!guest_thread.body.contains("class=\"post-footer\""));
    assert!(!guest_thread.body.contains("class=\"like-picker-wrap\""));
    assert!(!guest_thread
        .body
        .contains(&format!("hx-post=\"/posts/{opening_post_id}/bookmark\"")));
    assert!(!guest_thread
        .body
        .contains(&format!("hx-post=\"/posts/{opening_post_id}/report\"")));
    assert!(!guest_thread
        .body
        .contains("class=\"nf-post-btn post-quote-button\""));
    assert!(!guest_thread.body.contains("onclick=\"quotePost(this)\""));

    let member_thread = send_http(addr, "GET", &thread_path, Some(&member_cookie), &[], None).await;
    assert_eq!(member_thread.status, 200);
    assert!(member_thread.body.contains("class=\"post-footer\""));
    assert!(member_thread.body.contains("class=\"like-picker-wrap\""));
    assert!(member_thread
        .body
        .contains(&format!("hx-post=\"/posts/{opening_post_id}/bookmark\"")));
    assert!(member_thread
        .body
        .contains(&format!("hx-post=\"/posts/{opening_post_id}/report\"")));
    assert!(member_thread
        .body
        .contains("class=\"nf-post-btn post-quote-button\""));
    assert!(member_thread.body.contains("data-action=\"quote-post\""));
    let hidden_card = member_thread
        .body
        .split_once(&format!("id=\"post-{}\"", reply.id))
        .unwrap()
        .1
        .split_once("</article>")
        .unwrap()
        .0;
    assert!(hidden_card.contains("post-hidden-notice"));
    assert!(!hidden_card.contains("/report\""));
    assert!(!hidden_card.contains("/bookmark\""));
    assert!(!hidden_card.contains("/react\""));
    assert!(!hidden_card.contains("post-quote-button"));
    assert!(!hidden_card.contains("quotePost(this)"));

    let hidden_react = send_http(
        addr,
        "POST",
        &format!("/posts/{}/react", reply.id),
        Some(&member_cookie),
        &[("X-CSRF-Token", &member_csrf)],
        Some("kind=like"),
    )
    .await;
    assert_eq!(hidden_react.status, 404);
    let hidden_bookmark = send_http(
        addr,
        "POST",
        &format!("/posts/{}/bookmark", reply.id),
        Some(&member_cookie),
        &[("X-CSRF-Token", &member_csrf)],
        None,
    )
    .await;
    assert_eq!(hidden_bookmark.status, 404);
    let hidden_report = send_http(
        addr,
        "POST",
        &format!("/posts/{}/report", reply.id),
        Some(&member_cookie),
        &[("X-CSRF-Token", &member_csrf)],
        None,
    )
    .await;
    assert_eq!(hidden_report.status, 404);
    let guest_report = send_http(
        addr,
        "POST",
        &format!("/posts/{}/report", opening_post_id),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(guest_report.status, 401);
    let guest_react = send_http(
        addr,
        "POST",
        &format!("/posts/{opening_post_id}/react"),
        None,
        &[],
        Some("kind=like"),
    )
    .await;
    assert_eq!(guest_react.status, 401);
    let guest_bookmark = send_http(
        addr,
        "POST",
        &format!("/posts/{opening_post_id}/bookmark"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(guest_bookmark.status, 401);

    for (path, body) in [
        (format!("/posts/{}/react", reply.id), Some("kind=like")),
        (format!("/posts/{}/bookmark", reply.id), None),
        (format!("/posts/{}/report", reply.id), None),
    ] {
        let response = send_http(
            addr,
            "POST",
            &path,
            Some(&moderator_cookie),
            &[("X-CSRF-Token", &moderator_csrf)],
            body,
        )
        .await;
        assert_eq!(response.status, 200, "{path}");
    }

    let closed_page = send_http(
        addr,
        "GET",
        &format!("/threads/{closed_slug}.{closed_id}/"),
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(closed_page.status, 200);
    assert!(!closed_page
        .body
        .contains("class=\"nf-post-btn post-quote-button\""));
    assert!(!closed_page.body.contains("onclick=\"quotePost(this)\""));
    db.toggle_thread_lock(thread_id, 1).unwrap();
    let locked_page = send_http(addr, "GET", &thread_path, Some(&member_cookie), &[], None).await;
    assert_eq!(locked_page.status, 200);
    assert!(!locked_page
        .body
        .contains("class=\"nf-post-btn post-quote-button\""));
    assert!(!locked_page.body.contains("onclick=\"quotePost(this)\""));
    let draft = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/draft"),
        Some(&member_cookie),
        &[],
        Some(&format!("body=Draft+text&csrf_token={member_csrf}")),
    )
    .await;
    assert_eq!(draft.status, 403);
    assert_ne!(moderator_id, 1);
}

#[tokio::test]
async fn attachment_upload_enforces_scope_verification_cooldown_mute_and_rate_limit() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let general = create_test_forum(&db, "General", "members", "members");
    let staff_only = create_test_forum(&db, "Staff Posting", "staff", "members");
    let replies_closed = create_test_forum(&db, "No Replies", "members", "staff");
    let (thread_id, _) = db
        .create_thread(
            general,
            1,
            "Attachment thread",
            None,
            "Opening content",
            false,
        )
        .unwrap();
    let (closed_thread_id, _) = db
        .create_thread(
            replies_closed,
            1,
            "Closed replies",
            None,
            "Opening content",
            false,
        )
        .unwrap();
    let member_id = db
        .register_user("uploader", "uploader@example.test", "strong-pass-5678")
        .unwrap();
    let (member_cookie, csrf, _) = login_session(&db, "uploader", "strong-pass-5678");
    let addr = spawn_app(AppState::new(db.clone())).await;
    let guest = send_http(
        addr,
        "POST",
        "/attachments",
        None,
        &[],
        Some("data_url=invalid&thread_id=1&csrf_token=guest"),
    )
    .await;
    assert_eq!(guest.status, 401);

    let category_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&category_id={general}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(
        category_upload.status, 400,
        "authorized category scope reaches image validation"
    );
    let reply_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(
        reply_upload.status, 400,
        "authorized reply scope reaches image validation"
    );
    let denied_category = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&category_id={staff_only}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(denied_category.status, 403);
    let denied_reply = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={closed_thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(denied_reply.status, 403);

    db.toggle_thread_lock(thread_id, 1).unwrap();
    let locked_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(locked_upload.status, 403);
    db.toggle_thread_lock(thread_id, 1).unwrap();

    update_test_mail_settings(&db, true);
    let unverified_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(unverified_upload.status, 403);
    update_test_mail_settings(&db, false);

    let admin_cookie = login_session(&db, "admin", "strong-pass-1234").0;
    let admin_csrf = db
        .session_context(admin_cookie.trim_start_matches("neoforum_session="))
        .unwrap()
        .unwrap()
        .csrf_token;
    let cooldown_settings = send_http(
        addr,
        "POST",
        "/admin/settings",
        Some(&admin_cookie),
        &[],
        Some(&format!("forum_name=NeoForum&forum_logo_url=&language=en&new_account_cooldown_mins=5&csrf_token={admin_csrf}")),
    )
    .await;
    assert_eq!(cooldown_settings.status, 303);
    let cooldown_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(cooldown_upload.status, 429);
    let clear_cooldown = send_http(
        addr,
        "POST",
        "/admin/settings",
        Some(&admin_cookie),
        &[],
        Some(&format!("forum_name=NeoForum&forum_logo_url=&language=en&new_account_cooldown_mins=0&csrf_token={admin_csrf}")),
    )
    .await;
    assert_eq!(clear_cooldown.status, 303);

    assert!(db.mute_user(member_id, 1, 1, "test mute").unwrap());
    let muted_upload = send_http(
        addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(muted_upload.status, 429);
    db.unmute_user(member_id, 1).unwrap();

    let rate_addr = spawn_app(AppState::new(db)).await;
    for _ in 0..20 {
        let response = send_http(
            rate_addr,
            "POST",
            "/attachments",
            Some(&member_cookie),
            &[],
            Some(&format!(
                "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
            )),
        )
        .await;
        assert_eq!(response.status, 400);
    }
    let rate_limited = send_http(
        rate_addr,
        "POST",
        "/attachments",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "data_url=invalid&thread_id={thread_id}&csrf_token={csrf}"
        )),
    )
    .await;
    assert_eq!(rate_limited.status, 429);
}

#[tokio::test]
async fn notification_reads_are_post_only_and_moderators_only_get_the_report_queue() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let forum = create_test_forum(&db, "General", "members", "members");
    let (thread_id, _) = db
        .create_thread(
            forum,
            1,
            "Queue and notification",
            None,
            "Opening content",
            false,
        )
        .unwrap();
    let (_, posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    let post_id = posts[0].id;
    let member_id = db
        .register_user("reporter", "reporter@example.test", "strong-pass-5678")
        .unwrap();
    let moderator_id = db
        .register_user("queue-mod", "queue-mod@example.test", "strong-pass-9012")
        .unwrap();
    let _other_id = db
        .register_user("other", "other@example.test", "strong-pass-3456")
        .unwrap();
    db.set_user_moderator(moderator_id, 1, true).unwrap();
    db.react_to_post(post_id, member_id, "like").unwrap();
    assert_eq!(
        db.toggle_post_report(post_id, member_id).unwrap(),
        Some(true)
    );
    let (admin_cookie, admin_csrf, admin_id) = login_session(&db, "admin", "strong-pass-1234");
    let (member_cookie, _, _) = login_session(&db, "reporter", "strong-pass-5678");
    let (moderator_cookie, moderator_csrf, _) = login_session(&db, "queue-mod", "strong-pass-9012");
    let (other_cookie, _, _) = login_session(&db, "other", "strong-pass-3456");
    let admin_actor = db
        .session_context(admin_cookie.trim_start_matches("neoforum_session="))
        .unwrap()
        .unwrap()
        .actor();
    let notification = db.list_notifications(admin_id, admin_actor).unwrap()[0].clone();
    let report_id = db.list_reports_filtered("open", 10).unwrap()[0].id;
    let addr = spawn_app(AppState::new(db.clone())).await;

    let notifications_page = send_http(
        addr,
        "GET",
        "/notifications",
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(notifications_page.status, 200);
    assert!(notifications_page.body.contains(&format!(
        "action=\"/notifications/{}/read\"",
        notification.id
    )));
    assert!(notifications_page
        .body
        .contains("action=\"/notifications/read\""));

    let open_notification = send_http(
        addr,
        "GET",
        &format!("/notifications/{}", notification.id),
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(open_notification.status, 303);
    let expected_post_location = format!("/posts/{post_id}");
    assert_eq!(
        open_notification.header("location"),
        Some(expected_post_location.as_str())
    );
    assert!(!db.list_notifications(admin_id, admin_actor).unwrap()[0].is_read);

    let guest_open = send_http(
        addr,
        "GET",
        &format!("/notifications/{}", notification.id),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(guest_open.status, 303);
    assert_eq!(guest_open.header("location"), Some("/login"));
    let bad_csrf = send_http(
        addr,
        "POST",
        &format!("/notifications/{}/read", notification.id),
        Some(&admin_cookie),
        &[],
        Some("csrf_token=wrong"),
    )
    .await;
    assert_eq!(bad_csrf.status, 403);
    let wrong_owner = send_http(
        addr,
        "POST",
        &format!("/notifications/{}/read", notification.id),
        Some(&other_cookie),
        &[],
        Some("csrf_token=wrong"),
    )
    .await;
    assert_eq!(wrong_owner.status, 403);
    let wrong_owner_valid_csrf = send_http(
        addr,
        "POST",
        &format!("/notifications/{}/read", notification.id),
        Some(&other_cookie),
        &[],
        Some(&format!(
            "csrf_token={}",
            db.session_context(other_cookie.trim_start_matches("neoforum_session="))
                .unwrap()
                .unwrap()
                .csrf_token
        )),
    )
    .await;
    assert_eq!(wrong_owner_valid_csrf.status, 404);
    let guest_mark_read = send_http(
        addr,
        "POST",
        &format!("/notifications/{}/read", notification.id),
        None,
        &[],
        Some("csrf_token=guest"),
    )
    .await;
    assert_eq!(guest_mark_read.status, 303);
    assert_eq!(guest_mark_read.header("location"), Some("/login"));

    let mark_read = send_http(
        addr,
        "POST",
        &format!("/notifications/{}/read", notification.id),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}")),
    )
    .await;
    assert_eq!(mark_read.status, 303);
    assert_eq!(mark_read.header("location"), Some("/notifications"));
    assert!(db.list_notifications(admin_id, admin_actor).unwrap()[0].is_read);

    let moderator_queue = send_http(
        addr,
        "GET",
        "/admin/moderation",
        Some(&moderator_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(moderator_queue.status, 200);
    assert!(moderator_queue.body.contains("Queue and notification"));
    assert!(!moderator_queue.body.contains("href=\"/admin/settings\""));
    assert!(!moderator_queue.body.contains("href=\"/admin/forums\""));
    assert!(!moderator_queue.body.contains("id=\"audit-log\""));
    let moderator_settings = send_http(
        addr,
        "GET",
        "/admin/settings",
        Some(&moderator_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(moderator_settings.status, 303);
    assert_eq!(moderator_settings.header("location"), Some("/"));

    let resolve_report = send_http(
        addr,
        "POST",
        &format!("/admin/reports/{report_id}/resolve"),
        Some(&moderator_cookie),
        &[],
        Some(&format!("resolution=resolved&csrf_token={moderator_csrf}")),
    )
    .await;
    assert_eq!(resolve_report.status, 303);
    assert_eq!(db.list_reports_filtered("resolved", 10).unwrap().len(), 1);

    let admin_cookie = login_session(&db, "admin", "strong-pass-1234").0;
    let admin_csrf = db
        .session_context(admin_cookie.trim_start_matches("neoforum_session="))
        .unwrap()
        .unwrap()
        .csrf_token;
    let editable_forum = create_test_forum(&db, "Editable Forum", "members", "members");
    let admin_forums =
        send_http(addr, "GET", "/admin/forums", Some(&admin_cookie), &[], None).await;
    assert_eq!(admin_forums.status, 200);
    assert!(admin_forums.body.contains(&format!(
        "action=\"/admin/categories/{editable_forum}/update\""
    )));
    let update_body = format!("node_type=forum&name=Updated+Forum&description=New+description&view_access=everyone&post_access=members&reply_access=members&csrf_token={admin_csrf}");
    let stale_route = send_http(
        addr,
        "POST",
        &format!("/admin/categories/{editable_forum}/edit"),
        Some(&admin_cookie),
        &[],
        Some(&update_body),
    )
    .await;
    assert_eq!(stale_route.status, 404);
    let updated = send_http(
        addr,
        "POST",
        &format!("/admin/categories/{editable_forum}/update"),
        Some(&admin_cookie),
        &[],
        Some(&update_body),
    )
    .await;
    assert_eq!(updated.status, 303);

    assert_ne!(member_cookie, other_cookie);
    assert_ne!(moderator_id, member_id);
}

#[tokio::test]
async fn followed_thread_unsubscribe_supports_safe_get_and_rfc8058_one_click_post() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let follower_id = db
        .register_user("follower", "follower@example.test", "strong-pass-5678")
        .unwrap();
    let replier_id = db
        .register_user("replier", "replier@example.test", "strong-pass-9012")
        .unwrap();
    let cat_id = create_test_forum(&db, "General", "members", "members");
    let (tid, _) = db
        .create_thread(cat_id, 1, "Release Notes", None, "Hello world", false)
        .unwrap();
    db.toggle_thread_follow(follower_id, tid).unwrap();
    let targets = db
        .collect_followed_reply_email_targets(tid, replier_id, false)
        .unwrap();
    assert_eq!(targets.len(), 1);
    let token = targets[0].unsub_token.clone();

    let state = AppState::new(db.clone());
    let addr = spawn_app(state).await;

    // GET confirmation page is strictly read-only (safe against email link scanners)
    let confirm = send_http(
        addr,
        "GET",
        &format!("/email/unsubscribe?token={token}&thread={tid}"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(confirm.status, 200);
    assert!(confirm.body.contains("noindex, nofollow"));
    assert!(confirm.body.contains("Release Notes"));
    assert!(db.is_thread_followed(follower_id, tid).unwrap());
    assert!(
        db.get_account_profile(follower_id)
            .unwrap()
            .unwrap()
            .email_followed_replies
    );

    // Browser POST for single-thread unfollow only unfollows that thread
    let unfollow_one = send_http(
        addr,
        "POST",
        "/email/unsubscribe",
        None,
        &[],
        Some(&format!("token={token}&thread={tid}&scope=thread")),
    )
    .await;
    assert_eq!(unfollow_one.status, 200);
    assert!(!db.is_thread_followed(follower_id, tid).unwrap());
    assert!(
        db.get_account_profile(follower_id)
            .unwrap()
            .unwrap()
            .email_followed_replies
    );

    // RFC 8058 One-Click POST (token in query, List-Unsubscribe=One-Click in body) disables all followed emails
    let one_click = send_http(
        addr,
        "POST",
        &format!("/email/unsubscribe?token={token}"),
        None,
        &[],
        Some("List-Unsubscribe=One-Click"),
    )
    .await;
    assert_eq!(one_click.status, 200);
    assert!(
        !db.get_account_profile(follower_id)
            .unwrap()
            .unwrap()
            .email_followed_replies
    );
}

#[tokio::test]
async fn thread_creation_accepts_multiple_tags_and_filters_by_any_tag() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let forum = create_test_forum(&db, "Tagged Forum", "members", "members");
    let category = db.get_category_by_id(forum).unwrap().unwrap();
    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db.clone())).await;

    let created = send_http(
        addr,
        "POST",
        "/new",
        Some(&admin_cookie),
        &[],
        Some(&format!(
            "category_id={forum}&tags=%5B%22iPhone%2018%22%2C%22Guide%22%5D&title=Multi+tag+thread&body=Tagged+opening+post&csrf_token={admin_csrf}"
        )),
    )
    .await;
    assert_eq!(created.status, 303);
    let thread = db
        .list_new_posts()
        .unwrap()
        .into_iter()
        .find(|thread| thread.title == "Multi tag thread")
        .expect("created thread");
    assert_eq!(thread.tags, vec!["iPhone 18", "Guide"]);
    assert!(
        thread.prefix.is_none(),
        "composer tags must not be promoted to a title prefix automatically"
    );

    let too_many_tags = send_http(
        addr,
        "POST",
        "/new",
        Some(&admin_cookie),
        &[],
        Some(&format!(
            "category_id={forum}&tags=%5B%22One%22%2C%22Two%22%2C%22Three%22%2C%22Four%22%5D&title=Too+many+tags&body=Tagged+opening+post&csrf_token={admin_csrf}"
        )),
    )
    .await;
    assert_eq!(too_many_tags.status, 400);

    let category_url = format!("/forums/{}.{}/", category.slug, forum);
    let page = send_http(addr, "GET", &category_url, Some(&admin_cookie), &[], None).await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains(">iPhone 18<"));
    assert!(page.body.contains(">Guide<"));
    assert!(page.body.contains("href=\"/tags?tag=Guide\""));

    let row_start = page
        .body
        .find("class=\"thread-row")
        .expect("thread row is rendered");
    let row_body = &page.body[row_start..];
    let row_end = row_body.find("</article>").expect("thread row closes");
    let row = &row_body[..row_end];
    let title_position = row.find("Multi tag thread").expect("thread title in row");
    let first_tag_position = row.find(">iPhone 18<").expect("first tag in row");
    let second_tag_position = row.find(">Guide<").expect("second tag in row");
    assert!(first_tag_position > title_position);
    assert!(second_tag_position > title_position);

    let tag_page = send_http(
        addr,
        "GET",
        "/tags?tag=Guide",
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(tag_page.status, 200);
    assert!(tag_page.body.contains("Multi tag thread"));
    let missing_tag_page = send_http(
        addr,
        "GET",
        "/tags?tag=iPad",
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert!(!missing_tag_page.body.contains("Multi tag thread"));

    let filter_by_second_tag = send_http(
        addr,
        "GET",
        &format!("{category_url}?prefix=Guide"),
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert!(filter_by_second_tag.body.contains("Multi tag thread"));
    let filter_by_missing_tag = send_http(
        addr,
        "GET",
        &format!("{category_url}?prefix=iPad"),
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert!(!filter_by_missing_tag.body.contains("Multi tag thread"));
}

#[tokio::test]
async fn new_thread_picker_keeps_forum_hierarchy() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let apple = db
        .create_node(
            1,
            &NodeInput {
                node_type: "category",
                parent_id: None,
                name: "Apple",
                custom_slug: None,
                description: "",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let iphone = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(apple),
                name: "iPhone",
                custom_slug: None,
                description: "",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let iphone18 = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(iphone),
                name: "iPhone 18",
                custom_slug: None,
                description: "",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    db.create_thread(
        iphone18,
        1,
        "iPhone 18 Pro impressions",
        Some("iPhone 18"),
        "Opening post",
        false,
    )
    .unwrap();
    db.create_thread(
        iphone18,
        1,
        "iPhone 18 Pro Max impressions",
        Some("iPhone 18"),
        "Opening post",
        false,
    )
    .unwrap();
    db.create_thread(
        iphone,
        1,
        "iPhone buying guide",
        Some("Guide"),
        "Opening post",
        false,
    )
    .unwrap();
    let (admin_cookie, _, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db)).await;

    let page = send_http(
        addr,
        "GET",
        &format!("/new?cat={iphone18}"),
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(page.status, 200);
    assert!(page.body.contains("data-forum-picker"));
    assert!(page.body.contains("data-prefix-field"));
    assert!(page.body.contains("id=\"prefix-suggestions\""));
    assert!(page.body.contains("<option value=\"iPhone 18\"></option>"));
    assert!(page.body.contains("<option value=\"Guide\"></option>"));
    assert!(page
        .body
        .contains("data-parent-id=\"0\" data-name=\"Apple\" data-selectable=\"0\""));
    assert!(page.body.contains(&format!(
        "data-parent-id=\"{apple}\" data-name=\"iPhone\" data-selectable=\"1\""
    )));
    assert!(page.body.contains(&format!(
        "data-parent-id=\"{iphone}\" data-name=\"iPhone 18\" data-selectable=\"1\""
    )));
    assert!(page
        .body
        .contains(&format!("option value=\"{iphone18}\" selected")));
}

#[tokio::test]
async fn category_page_lists_child_forum_threads_inline_without_tabs() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let community = db
        .create_node(
            1,
            &NodeInput {
                node_type: "category",
                parent_id: None,
                name: "NeoTiler & Community",
                custom_slug: None,
                description: "Product releases, community news, and Mac workflow discussion.",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let announcements = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(community),
                name: "Announcements & Releases",
                custom_slug: None,
                description: "Official updates and release notes.",
                sort_order: Some(1),
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let general = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(community),
                name: "General & Community",
                custom_slug: None,
                description: "Favorite Mac apps, indie software discussions, and community talk.",
                sort_order: Some(2),
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "members",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    for index in 0..9 {
        db.create_thread(
            announcements,
            1,
            &format!("Announcement thread {index}"),
            None,
            "Body",
            false,
        )
        .unwrap();
    }
    db.create_thread(general, 1, "General discussion thread", None, "Body", false)
        .unwrap();
    let category = db.get_category_by_id(community).unwrap().unwrap();
    let addr = spawn_app(AppState::new(db)).await;

    let page = send_http(
        addr,
        "GET",
        &format!("/forums/{}.{}/", category.slug, community),
        None,
        &[("Host", "forum.example.test")],
        None,
    )
    .await;
    assert_eq!(page.status, 200);
    assert!(!page.body.contains("class=\"nf-tabs\""));
    assert!(!page.body.contains("subforums-heading"));
    assert!(!page.body.contains("Sub-forums"));
    assert!(!page.body.contains("class=\"node-row\""));
    assert!(page.body.contains("Announcements &amp; Releases"));
    assert!(page.body.contains("Official updates and release notes."));
    assert!(page.body.contains("General &amp; Community"));
    assert!(page
        .body
        .contains("Favorite Mac apps, indie software discussions, and community talk."));

    let announcements_start = page
        .body
        .find("Announcements &amp; Releases")
        .expect("announcements section");
    let general_start = page
        .body
        .find("General &amp; Community")
        .expect("general section");
    let announcements_section = &page.body[announcements_start..general_start];
    assert_eq!(
        announcements_section.matches("class=\"thread-row").count(),
        8,
        "each child forum section is capped at eight recent threads"
    );
    assert!(announcements_section.contains("Announcement thread 8"));
    assert!(page.body.contains("General discussion thread"));
}

#[tokio::test]
async fn category_page_supports_local_prefix_status_and_sort_filters() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let macbooks = create_test_forum(&db, "MacBooks", "everyone", "members");
    let other_forum = create_test_forum(&db, "Other Forum", "everyone", "members");
    let (deal_id, _) = db
        .create_thread(
            macbooks,
            1,
            "MacBook Deal Thread",
            Some("Deals"),
            "Body",
            false,
        )
        .unwrap();
    let (guide_id, _) = db
        .create_thread(
            macbooks,
            1,
            "MacBook Guide Thread",
            Some("Guide"),
            "Body",
            true,
        )
        .unwrap();
    let _ = db
        .create_thread(
            other_forum,
            1,
            "Other Forum Thread",
            Some("OtherTag"),
            "Body",
            false,
        )
        .unwrap();
    db.add_reply(deal_id, 1, "First reply on deal").unwrap();
    let _ = guide_id;
    let cat = db.get_category_by_id(macbooks).unwrap().unwrap();
    let empty_forum = create_test_forum(&db, "Empty Forum", "everyone", "everyone");
    let empty_cat = db.get_category_by_id(empty_forum).unwrap().unwrap();
    let (admin_cookie, _, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db)).await;

    let base_url = format!("/forums/{}.{}/", cat.slug, macbooks);
    let unfiltered = send_http(
        addr,
        "GET",
        &base_url,
        None,
        &[("Host", "forum.example.test")],
        None,
    )
    .await;
    assert_eq!(unfiltered.status, 200);
    assert!(!unfiltered.body.contains("class=\"nf-tabs\""));
    assert!(unfiltered.body.contains("MacBook Deal Thread"));
    assert!(unfiltered.body.contains("MacBook Guide Thread"));
    assert!(unfiltered.body.contains("Sort by"));
    assert!(unfiltered.body.contains("Deals"));
    assert!(unfiltered.body.contains("Guide"));
    assert!(!unfiltered.body.contains("OtherTag"));
    assert!(!unfiltered.body.contains("Filter by forum"));
    assert!(unfiltered
        .body
        .contains("<meta name=\"robots\" content=\"index, follow, max-image-preview:large\" />"));

    let empty_url = format!("/forums/{}.{}/", empty_cat.slug, empty_forum);
    let empty_page = send_http(
        addr,
        "GET",
        &empty_url,
        Some(&admin_cookie),
        &[("Host", "forum.example.test")],
        None,
    )
    .await;
    assert_eq!(empty_page.status, 200);
    assert!(empty_page
        .body
        .contains(&format!("href=\"/new?cat={empty_forum}\"")));

    let by_prefix = send_http(
        addr,
        "GET",
        &format!("{base_url}?prefix=Deals"),
        None,
        &[("Host", "forum.example.test")],
        None,
    )
    .await;
    assert_eq!(by_prefix.status, 200);
    assert!(by_prefix.body.contains("MacBook Deal Thread"));
    assert!(!by_prefix.body.contains("MacBook Guide Thread"));
    assert!(by_prefix.body.contains("Prefix: Deals"));
    assert!(by_prefix
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));
    assert!(by_prefix.body.contains(&format!(
        "<link rel=\"canonical\" href=\"http://forum.example.test{base_url}\" />"
    )));

    let unanswered = send_http(
        addr,
        "GET",
        &format!("{base_url}?status=unanswered&sort=newest"),
        None,
        &[("Host", "forum.example.test")],
        None,
    )
    .await;
    assert_eq!(unanswered.status, 200);
    assert!(unanswered.body.contains("MacBook Guide Thread"));
    assert!(!unanswered.body.contains("MacBook Deal Thread"));
    assert!(unanswered
        .body
        .contains("<meta name=\"robots\" content=\"noindex, follow\" />"));
}

#[tokio::test]
async fn forum_scoped_moderators_only_see_and_act_on_assigned_forums() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let forum_a = create_test_forum(&db, "Scoped A", "members", "members");
    let forum_b = create_test_forum(&db, "Scoped B", "members", "members");
    let (thread_a, slug_a) = db
        .create_thread(forum_a, 1, "Scoped A thread", None, "Opening A", false)
        .unwrap();
    let (thread_b, slug_b) = db
        .create_thread(forum_b, 1, "Scoped B thread", None, "Opening B", false)
        .unwrap();
    let (_, posts_a) = db.get_thread_and_posts(thread_a, false).unwrap().unwrap();
    let (_, posts_b) = db.get_thread_and_posts(thread_b, false).unwrap().unwrap();
    let reporter_id = db
        .register_user(
            "scope-reporter",
            "reporter@example.test",
            "strong-pass-5678",
        )
        .unwrap();
    let scoped_id = db
        .register_user("scope-mod", "scope-mod@example.test", "strong-pass-9012")
        .unwrap();
    let (scoped_before_cookie, _, _) = login_session(&db, "scope-mod", "strong-pass-9012");
    let scoped_before_token = scoped_before_cookie.trim_start_matches("neoforum_session=");
    assert_eq!(
        db.toggle_post_report(posts_a[0].id, reporter_id).unwrap(),
        Some(true)
    );
    assert_eq!(
        db.toggle_post_report(posts_b[0].id, reporter_id).unwrap(),
        Some(true)
    );
    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db.clone())).await;

    let scope_page = send_http(
        addr,
        "GET",
        &format!("/admin/members/{scoped_id}/forum-moderation"),
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(scope_page.status, 200);
    assert!(scope_page.body.contains("Forum moderator scopes"));
    assert!(scope_page.body.contains("name=\"global_moderator\""));
    assert!(scope_page
        .body
        .contains(&format!("name=\"scope_{forum_a}\"")));
    assert!(scope_page
        .body
        .contains(&format!("name=\"scope_{forum_b}\"")));

    let assignment = send_http(
        addr,
        "POST",
        &format!("/admin/members/{scoped_id}/forum-moderation"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&scope_{forum_a}=1")),
    )
    .await;
    assert_eq!(assignment.status, 303);
    assert_eq!(
        db.forum_moderator_category_ids(scoped_id).unwrap(),
        vec![forum_a]
    );
    assert!(db.user_moderates_thread(scoped_id, thread_a).unwrap());
    assert!(!db.user_moderates_thread(scoped_id, thread_b).unwrap());
    assert!(db.session_context(scoped_before_token).unwrap().is_none());
    let (audit_rows, _) = db.list_audit_logs_filtered("members", 0, 20).unwrap();
    assert!(audit_rows
        .iter()
        .any(|row| row.action == "update_forum_moderator_scopes"));

    let members_page = send_http(
        addr,
        "GET",
        "/admin/members?q=scope-mod",
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(members_page.status, 200);
    assert!(members_page
        .body
        .contains(&format!("/admin/members/{scoped_id}/forum-moderation")));
    assert!(members_page.body.contains("Edit moderator access"));
    assert!(members_page.body.contains("data-adm-member-search"));
    assert!(members_page.body.contains("data-adm-member-results"));
    assert!(members_page.body.contains("data-adm-member-count"));
    assert!(!members_page
        .body
        .contains(&format!("/users/{scoped_id}/moderator")));

    let (scoped_cookie, scoped_csrf, _) = login_session(&db, "scope-mod", "strong-pass-9012");
    let profile_page =
        send_http(addr, "GET", "/u/scope-mod", Some(&scoped_cookie), &[], None).await;
    assert_eq!(profile_page.status, 200);
    assert!(profile_page.body.contains("href=\"/admin/moderation\""));
    let moderation_page = send_http(
        addr,
        "GET",
        "/admin/moderation",
        Some(&scoped_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(moderation_page.status, 200);
    assert!(moderation_page.body.contains("Scoped A thread"));
    assert!(!moderation_page.body.contains("Scoped B thread"));

    let thread_a_page = send_http(
        addr,
        "GET",
        &format!("/threads/{slug_a}.{thread_a}/"),
        Some(&scoped_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(thread_a_page.status, 200);
    assert!(thread_a_page
        .body
        .contains(&format!("/threads/{thread_a}/pin")));
    let thread_b_page = send_http(
        addr,
        "GET",
        &format!("/threads/{slug_b}.{thread_b}/"),
        Some(&scoped_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(thread_b_page.status, 200);
    assert!(!thread_b_page
        .body
        .contains(&format!("/threads/{thread_b}/pin")));

    let pin_a = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_a}/pin"),
        Some(&scoped_cookie),
        &[],
        Some(&format!("csrf_token={scoped_csrf}")),
    )
    .await;
    assert_eq!(pin_a.status, 303);
    let pin_b = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_b}/pin"),
        Some(&scoped_cookie),
        &[],
        Some(&format!("csrf_token={scoped_csrf}")),
    )
    .await;
    assert_eq!(pin_b.status, 403);

    let global_assignment = send_http(
        addr,
        "POST",
        &format!("/admin/members/{scoped_id}/forum-moderation"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&global_moderator=1")),
    )
    .await;
    assert_eq!(global_assignment.status, 303);
    let global_target = db
        .forum_moderator_target(scoped_id)
        .unwrap()
        .expect("scoped member still exists");
    assert!(global_target.is_moderator);
    assert!(db
        .forum_moderator_category_ids(scoped_id)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn moderators_assign_thread_prefixes_and_members_cannot() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    db.register_user("member", "member@example.test", "strong-pass-5678")
        .unwrap();
    let forum_id = create_test_forum(&db, "General", "members", "members");
    db.set_tag_metadata(1, "Announcement", "", "#123456")
        .unwrap();
    let (thread_id, slug) = db
        .create_thread_with_tags(
            forum_id,
            1,
            "Prefix assignment test",
            &["Guide".to_string()],
            "Opening post",
            false,
        )
        .unwrap();
    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "strong-pass-1234");
    let (member_cookie, member_csrf, _) = login_session(&db, "member", "strong-pass-5678");
    let addr = spawn_app(AppState::new(db.clone())).await;
    let path = format!("/threads/{slug}.{thread_id}/");

    let admin_page = send_http(addr, "GET", &path, Some(&admin_cookie), &[], None).await;
    assert_eq!(admin_page.status, 200);
    assert!(admin_page.body.contains("/prefix"));
    assert!(admin_page.body.contains("option value=\"Announcement\""));
    assert!(admin_page.body.contains("option value=\"Guide\""));

    let member_page = send_http(addr, "GET", &path, Some(&member_cookie), &[], None).await;
    assert_eq!(member_page.status, 200);
    assert!(!member_page
        .body
        .contains(&format!("/threads/{thread_id}/prefix")));

    let assigned = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/prefix"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&prefix=Announcement")),
    )
    .await;
    assert_eq!(assigned.status, 303);
    let (thread, _) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.prefix.as_deref(), Some("Announcement"));
    assert_eq!(thread.prefix_color, "#123456");

    let member_attempt = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/prefix"),
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}&prefix=Announcement")),
    )
    .await;
    assert_eq!(member_attempt.status, 403);

    let invalid = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/prefix"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&prefix=NotManaged")),
    )
    .await;
    assert_eq!(invalid.status, 400);

    let cleared = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/prefix"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&prefix=")),
    )
    .await;
    assert_eq!(cleared.status, 303);
    let (thread, _) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.prefix, None);

    let ordinary_tag = send_http(
        addr,
        "POST",
        &format!("/threads/{thread_id}/prefix"),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&prefix=Guide")),
    )
    .await;
    assert_eq!(ordinary_tag.status, 303);
    let (thread, _) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.prefix.as_deref(), Some("Guide"));
}

#[tokio::test]
async fn post_install_endpoint_is_blocked_and_does_not_write_uploads() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let uploads_dir = std::env::temp_dir().join(format!(
        "neoforum-install-guard-{}",
        neo_forum::security::generate_token()
    ));
    std::fs::create_dir_all(&uploads_dir).unwrap();
    let sentinel = uploads_dir.join("forum-logo.png");
    std::fs::write(&sentinel, b"original-logo").unwrap();

    let addr = spawn_app(AppState::new(db).with_uploads_dir(&uploads_dir)).await;

    let login_page = send_http(addr, "GET", "/login", None, &[], None).await;
    assert_eq!(login_page.status, 200);
    let auth_csrf = login_page
        .cookie("neoforum_auth_csrf")
        .expect("pre-auth csrf cookie");
    let cookie = format!("neoforum_auth_csrf={auth_csrf}");
    let one_px_png = "data%3Aimage%2Fpng%3Bbase64%2CiVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk%2BM9QDwADhgGAWjR9awAAAABJRU5ErkJggg%3D%3D";
    let body = format!(
        "forum_name=Hijacked&forum_logo_url=&logo_upload_data={one_px_png}&language=en&username=newadmin&email=new%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token={auth_csrf}"
    );
    let res = send_http(addr, "POST", "/install", Some(&cookie), &[], Some(&body)).await;
    assert_eq!(res.status, 404);
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"original-logo");
    let _ = std::fs::remove_dir_all(&uploads_dir);
}

#[tokio::test]
async fn registration_enforces_case_insensitive_ascii_usernames() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let addr = spawn_app(AppState::new(db.clone())).await;

    let reg_page = send_http(addr, "GET", "/register", None, &[], None).await;
    let csrf = reg_page
        .cookie("neoforum_auth_csrf")
        .expect("pre-auth csrf cookie");
    let cookie = format!("neoforum_auth_csrf={csrf}");

    // Case variant of existing admin username must fail.
    let dup_body = format!(
        "username=Admin&email=impostor%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token={csrf}"
    );
    let dup = send_http(
        addr,
        "POST",
        "/register",
        Some(&cookie),
        &[],
        Some(&dup_body),
    )
    .await;
    assert_ne!(dup.status, 303);
    assert!(db
        .register_user("ADMIN", "dup@example.com", "Hawk-River-Lantern-Quartz!37")
        .is_err());

    // Cyrillic homoglyph ('а' U+0430) must be rejected with 400.
    let homo_body = format!(
        "username=%D0%B0dmin&email=homo%40example.com&password=Hawk-River-Lantern-Quartz%2137&password_confirm=Hawk-River-Lantern-Quartz%2137&csrf_token={csrf}"
    );
    let homo = send_http(
        addr,
        "POST",
        "/register",
        Some(&cookie),
        &[],
        Some(&homo_body),
    )
    .await;
    assert_eq!(homo.status, 400);
}

#[tokio::test]
async fn csp_nonce_does_not_leak_into_user_markdown_and_admin_has_no_inline_script() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let forum_id = create_test_forum(&db, "Security Forum", "members", "members");
    let (thread_id, slug) = db
        .create_thread(
            forum_id,
            1,
            "CSP Nonce Isolation Check",
            None,
            "Literal placeholder: ![probe](https://example.test/p?n=__NEOFORUM_CSP_NONCE__)",
            false,
        )
        .unwrap();
    let (admin_cookie, _, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db)).await;

    let thread_res = send_http(
        addr,
        "GET",
        &format!("/threads/{slug}.{thread_id}/"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(thread_res.status, 200);
    let csp = thread_res
        .header("content-security-policy")
        .expect("csp header");
    let nonce_start = csp.find("'nonce-").expect("script nonce in csp") + "'nonce-".len();
    let nonce_end = csp[nonce_start..].find('\'').expect("closing quote");
    let nonce = &csp[nonce_start..nonce_start + nonce_end];
    assert!(nonce.len() >= 32);
    // JSON-LD tags receive the real nonce.
    assert!(thread_res
        .body
        .contains(&format!("type=\"application/ld+json\" nonce=\"{nonce}\"")));
    // User markdown keeps the literal string and never leaks the real nonce.
    assert!(thread_res.body.contains("?n=__NEOFORUM_CSP_NONCE__"));
    assert!(!thread_res.body.contains(&format!("?n={nonce}")));

    // Admin pages must not embed inline <script> blocks without a src attribute.
    let admin_res = send_http(addr, "GET", "/admin", Some(&admin_cookie), &[], None).await;
    assert_eq!(admin_res.status, 200);
    assert!(admin_res.body.contains("tokens.css?v=30"));
    for chunk in admin_res.body.split("<script").skip(1) {
        let attrs = chunk.split('>').next().unwrap_or("");
        assert!(
            attrs.contains("src="),
            "unexpected inline script in admin layout: <script{attrs}>"
        );
    }
}

#[tokio::test]
async fn unsubscribe_token_does_not_leak_private_or_deleted_thread_titles() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("member", "member@example.com", "strong-pass-5678")
        .unwrap();
    let public_forum = create_test_forum(&db, "Public Forum", "members", "members");
    let staff_forum = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: None,
                name: "Staff Only",
                custom_slug: None,
                description: "Private staff forum",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "staff",
                post_access: "staff",
                reply_access: "staff",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();

    let (pub_tid, _) = db
        .create_thread(
            public_forum,
            member_id,
            "Public Thread",
            None,
            "Hello world",
            false,
        )
        .unwrap();
    let (staff_tid, _) = db
        .create_thread(
            staff_forum,
            1,
            "Top Secret Staff Plan",
            None,
            "Confidential",
            false,
        )
        .unwrap();
    let (deleted_tid, _) = db
        .create_thread(
            public_forum,
            1,
            "Deleted Secret Draft",
            None,
            "Removed",
            false,
        )
        .unwrap();
    db.delete_thread(deleted_tid, 1).unwrap();

    db.toggle_thread_follow(member_id, pub_tid).unwrap();
    let targets = db
        .collect_followed_reply_email_targets(pub_tid, 1, false)
        .unwrap();
    let token = &targets[0].unsub_token;

    let addr = spawn_app(AppState::new(db)).await;
    let staff_res = send_http(
        addr,
        "GET",
        &format!("/email/unsubscribe?token={token}&thread={staff_tid}"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(staff_res.status, 200);
    assert!(!staff_res.body.contains("Top Secret Staff Plan"));

    let deleted_res = send_http(
        addr,
        "GET",
        &format!("/email/unsubscribe?token={token}&thread={deleted_tid}"),
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(deleted_res.status, 200);
    assert!(!deleted_res.body.contains("Deleted Secret Draft"));
}

#[tokio::test]
async fn hidden_posts_muted_edits_and_private_moved_threads_are_blocked() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("member", "member@example.com", "strong-pass-5678")
        .unwrap();
    let public_forum = create_test_forum(&db, "Public", "members", "members");
    let admin_forum = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: None,
                name: "Admin Vault",
                custom_slug: None,
                description: "Admin only",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "admin",
                post_access: "admin",
                reply_access: "admin",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();

    let (tid1, _) = db
        .create_thread(
            public_forum,
            member_id,
            "Moderation Leak Test",
            None,
            "HiddenOpMarkerUniqueToken initial body",
            false,
        )
        .unwrap();
    let reply_id = db
        .add_reply(tid1, member_id, "HiddenReplyMarkerUniqueToken reply body")
        .unwrap()
        .id;
    let (_, posts) = db.get_thread_and_posts(tid1, true).unwrap().unwrap();
    let op_id = posts[0].id;
    db.toggle_bookmark(member_id, reply_id).unwrap();

    // Hide both OP and reply.
    db.set_post_hidden(op_id, 1, true).unwrap();
    db.set_post_hidden(reply_id, 1, true).unwrap();

    let (member_cookie, member_csrf, _) = login_session(&db, "member", "strong-pass-5678");
    let addr = spawn_app(AppState::new(db.clone())).await;

    // 1. Profile recent posts must not expose hidden posts.
    let profile = send_http(addr, "GET", "/u/member", Some(&member_cookie), &[], None).await;
    assert_eq!(profile.status, 200);
    assert!(!profile.body.contains("HiddenOpMarkerUniqueToken"));
    assert!(!profile.body.contains("HiddenReplyMarkerUniqueToken"));

    // 2. Hover preview must not expose hidden OP.
    let preview = send_http(
        addr,
        "GET",
        &format!("/threads/{tid1}/preview"),
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert!(!preview.body.contains("HiddenOpMarkerUniqueToken"));

    // 3. FTS search must not match hidden reply or OP.
    let search = send_http(
        addr,
        "GET",
        "/search?q=HiddenReplyMarkerUniqueToken",
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(search.status, 200);
    assert!(!search.body.contains("Moderation Leak Test"));

    // 4. Bookmarks and account export must not expose hidden posts.
    let bookmarks = send_http(addr, "GET", "/bookmarks", Some(&member_cookie), &[], None).await;
    assert!(!bookmarks.body.contains("HiddenReplyMarkerUniqueToken"));
    let export = send_http(
        addr,
        "GET",
        "/account/export",
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(export.status, 200);
    assert!(!export.body.contains("HiddenOpMarkerUniqueToken"));
    assert!(!export.body.contains("HiddenReplyMarkerUniqueToken"));

    // 5. Author cannot edit or delete their hidden post.
    let edit_hidden = send_http(
        addr,
        "POST",
        &format!("/posts/{reply_id}/edit"),
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}&body=Sneaky+update")),
    )
    .await;
    assert_eq!(edit_hidden.status, 403);
    let del_hidden = send_http(
        addr,
        "POST",
        &format!("/posts/{reply_id}/delete"),
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}")),
    )
    .await;
    assert_eq!(del_hidden.status, 403);

    // 6. Unhide reply, mute member -> muted author cannot edit.
    db.set_post_hidden(reply_id, 1, false).unwrap();
    db.mute_user(member_id, 1, 1, "spam").unwrap();
    let muted_edit = send_http(
        addr,
        "POST",
        &format!("/posts/{reply_id}/edit"),
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}&body=Muted+spam+edit")),
    )
    .await;
    assert_eq!(muted_edit.status, 429);

    // 7. Unmute, move thread to admin-only vault -> bookmarks, export, and edit/delete blocked.
    db.unmute_user(member_id, 1).unwrap();
    db.move_thread(tid1, admin_forum, 1).unwrap();
    let moved_bookmarks =
        send_http(addr, "GET", "/bookmarks", Some(&member_cookie), &[], None).await;
    assert!(!moved_bookmarks
        .body
        .contains("HiddenReplyMarkerUniqueToken"));
    let moved_export = send_http(
        addr,
        "GET",
        "/account/export",
        Some(&member_cookie),
        &[],
        None,
    )
    .await;
    assert!(!moved_export.body.contains("HiddenReplyMarkerUniqueToken"));
    let moved_edit = send_http(
        addr,
        "POST",
        &format!("/posts/{reply_id}/edit"),
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}&body=Moved+thread+edit")),
    )
    .await;
    assert_eq!(moved_edit.status, 404);
}

#[tokio::test]
async fn fts5_search_handles_uppercase_boolean_operators_without_500() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let forum_id = create_test_forum(&db, "Apple Silicon", "members", "members");
    db.create_thread(
        forum_id,
        1,
        "M5 or M6 MacBook Pro Comparison",
        None,
        "Testing M5 and M6 chips side by side.",
        false,
    )
    .unwrap();
    let addr = spawn_app(AppState::new(db)).await;

    for q in ["M5+OR+M6", "mac+NOT", "AND", "OR", "NOT"] {
        let res = send_http(addr, "GET", &format!("/search?q={q}"), None, &[], None).await;
        assert_eq!(res.status, 200, "search crashed on query {q}");
    }
}

#[tokio::test]
async fn preview_body_requires_auth_csrf_and_supports_long_post_bodies() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db)).await;

    // GET /preview-body is no longer accepted.
    let get_res = send_http(addr, "GET", "/preview-body?body=hello", None, &[], None).await;
    assert_eq!(get_res.status, 405);

    // Unauthenticated POST is rejected with 401.
    let unauth = send_http(
        addr,
        "POST",
        "/preview-body",
        None,
        &[],
        Some("csrf_token=fake&body=hello"),
    )
    .await;
    assert_eq!(unauth.status, 401);

    // Invalid CSRF is rejected with 403.
    let bad_csrf = send_http(
        addr,
        "POST",
        "/preview-body",
        Some(&admin_cookie),
        &[],
        Some("csrf_token=wrong&body=hello"),
    )
    .await;
    assert_eq!(bad_csrf.status, 403);

    // Authenticated POST handles >10 KB Markdown bodies cleanly with noindex.
    let long_chunk = "LongMarkdownWord ".repeat(650);
    let body = format!("csrf_token={admin_csrf}&body=**PreviewTitle**+{long_chunk}");
    let ok = send_http(
        addr,
        "POST",
        "/preview-body",
        Some(&admin_cookie),
        &[],
        Some(&body),
    )
    .await;
    assert_eq!(ok.status, 200);
    assert_eq!(ok.header("x-robots-tag"), Some("noindex, nofollow"));
    assert!(ok.body.contains("<strong>PreviewTitle</strong>"));
}

#[tokio::test]
async fn account_security_rate_limits_and_root_delete_clears_cookie_and_drafts() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user(
            "member",
            "member@example.com",
            "Hawk-River-Lantern-Quartz!37",
        )
        .unwrap();
    let forum_id = create_test_forum(&db, "General", "members", "members");
    let (tid, _) = db
        .create_thread(forum_id, 1, "Draft Thread", None, "Opening text", false)
        .unwrap();
    db.save_reply_draft(member_id, tid, "Unsaved member draft")
        .unwrap();
    db.mark_thread_read(member_id, tid).unwrap();

    let (member_cookie, member_csrf, _) =
        login_session(&db, "member", "Hawk-River-Lantern-Quartz!37");
    let addr = spawn_app(AppState::new(db.clone())).await;

    // 6th email update attempt within 15m triggers 429 rate limit.
    let mut saw_429 = false;
    for i in 0..6 {
        let res = send_http(
            addr,
            "POST",
            "/account/email",
            Some(&member_cookie),
            &[],
            Some(&format!(
                "csrf_token={member_csrf}&current_password=wrong&email=user{i}%40example.com"
            )),
        )
        .await;
        if res.status == 429 {
            saw_429 = true;
            break;
        }
    }
    assert!(
        saw_429,
        "expected /account/email to rate-limit after 5 attempts"
    );

    // Account deletion at root deploy emits Path=/ cookie clear and removes drafts.
    let del = send_http(
        addr,
        "POST",
        "/account/delete",
        Some(&member_cookie),
        &[],
        Some(&format!(
            "csrf_token={member_csrf}&current_password=Hawk-River-Lantern-Quartz%2137"
        )),
    )
    .await;
    assert_eq!(del.status, 303);
    let set_cookie = del
        .headers
        .iter()
        .find(|(k, v)| k.eq_ignore_ascii_case("set-cookie") && v.contains("neoforum_session="))
        .map(|(_, v)| v.as_str())
        .expect("session clear cookie");
    assert!(
        set_cookie.contains("Path=/;"),
        "expected root Path=/ on session clear cookie, got: {set_cookie}"
    );
    assert_eq!(db.get_reply_draft(member_id, tid).unwrap(), None);
}

#[tokio::test]
async fn subpath_root_healthz_htmx_polling_and_mention_word_boundaries_work() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let al_id = db
        .register_user("ali", "ali@example.com", "strong-pass-1111")
        .unwrap();
    let alice_id = db
        .register_user("alice", "alice@example.com", "strong-pass-2222")
        .unwrap();
    let forum_id = create_test_forum(&db, "Community", "members", "members");
    let (tid, _) = db
        .create_thread(forum_id, 1, "Mention Test", None, "Hello everyone", false)
        .unwrap();
    db.add_reply(tid, 1, "Thanks @alice for the report!")
        .unwrap();

    // Exact mention boundary: @alice notifies alice, NOT ali.
    let ali_notifs = db
        .list_notifications(al_id, db.actor_for_user(al_id).unwrap())
        .unwrap();
    let alice_notifs = db
        .list_notifications(alice_id, db.actor_for_user(alice_id).unwrap())
        .unwrap();
    assert!(
        ali_notifs.is_empty(),
        "short username prefix falsely notified"
    );
    assert_eq!(alice_notifs.len(), 1);
    assert_eq!(alice_notifs[0].kind, "mention");

    let (admin_cookie, _, _) = login_session(&db, "admin", "strong-pass-1234");
    let addr = spawn_app(AppState::new(db).with_base_path("/social")).await;

    // Both root /healthz (for Docker HEALTHCHECK) and /social/healthz succeed.
    let root_health = send_http(addr, "GET", "/healthz", None, &[], None).await;
    assert_eq!(root_health.status, 200);
    assert_eq!(root_health.body, "ok");
    let sub_health = send_http(addr, "GET", "/social/healthz", None, &[], None).await;
    assert_eq!(sub_health.status, 200);
    assert_eq!(sub_health.body, "ok");

    // Logged-in page issues only one unread-count poller using innerHTML (not outerHTML).
    let home = send_http(addr, "GET", "/social/", Some(&admin_cookie), &[], None).await;
    assert_eq!(home.status, 200);
    assert_eq!(
        home.body
            .matches("hx-get=\"/social/notifications/unread-count\"")
            .count(),
        1
    );
    assert!(home.body.contains("data-notif-badge-source"));
    assert!(home.body.contains("hx-swap=\"innerHTML\""));
    assert!(home.body.contains("data-notif-badge-mirror"));
}

#[tokio::test]
async fn solved_threads_emit_qapage_schema_enforce_permissions_and_support_forum_rss() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "strong-pass-1234")
        .unwrap();
    let uploads_dir = std::env::temp_dir().join(format!(
        "neoforum_v108_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&uploads_dir).unwrap();
    image::RgbaImage::from_pixel(120, 200, image::Rgba([10, 120, 90, 255]))
        .save(uploads_dir.join("a-portrait9.png"))
        .unwrap();

    let public_forum = create_test_forum(&db, "Support Desk", "members", "members");
    let staff_forum = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: None,
                name: "Staff Notes",
                custom_slug: None,
                description: "Staff-only forum",
                sort_order: None,
                display_in_list: true,
                allow_posting: true,
                view_access: "staff",
                post_access: "staff",
                reply_access: "staff",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let alice_id = db
        .register_user("alice", "alice@example.test", "strong-pass-alice")
        .unwrap();
    let bob_id = db
        .register_user("bob", "bob@example.test", "strong-pass-bob")
        .unwrap();
    db.register_user("carol", "carol@example.test", "strong-pass-carol")
        .unwrap();

    let (tid, slug) = db
        .create_thread(
            public_forum,
            alice_id,
            "How do I enable trackpad gestures?",
            None,
            "Question body ![portrait](/i/portrait9)",
            false,
        )
        .unwrap();
    let (_, initial_posts) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    let op_id = initial_posts[0].id;
    let reply1 = db
        .add_reply(tid, bob_id, "Open Preferences and toggle Trackpad Bridge.")
        .unwrap();
    let reply2 = db
        .add_reply(tid, bob_id, "You can also restart the helper daemon.")
        .unwrap();
    db.create_thread(
        staff_forum,
        1,
        "Internal Staff Topic",
        None,
        "Confidential staff text",
        false,
    )
    .unwrap();

    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "strong-pass-1234");
    let (alice_cookie, alice_csrf, _) = login_session(&db, "alice", "strong-pass-alice");
    let (carol_cookie, carol_csrf, _) = login_session(&db, "carol", "strong-pass-carol");

    let addr = spawn_app(AppState::new(db.clone()).with_uploads_dir(uploads_dir.clone())).await;
    let thread_path = format!("/threads/{slug}.{tid}/");

    // Unsolved thread emits DiscussionForumPosting and real portrait dimensions (120x200) with LCP priority.
    let before = send_http(
        addr,
        "GET",
        &thread_path,
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(before.status, 200);
    assert!(json_ld_schema(&before.body, "DiscussionForumPosting").is_some());
    assert!(json_ld_schema(&before.body, "QAPage").is_none());
    assert!(before.body.contains("width=\"120\""));
    assert!(before.body.contains("height=\"200\""));
    assert!(before.body.contains("fetchpriority=\"high\""));

    // Bystander cannot mark a solution; OP cannot mark the opening post.
    let carol_try = send_http(
        addr,
        "POST",
        &format!("/posts/{}/solution", reply1.id),
        Some(&carol_cookie),
        &[],
        Some(&format!("csrf_token={carol_csrf}")),
    )
    .await;
    assert_eq!(carol_try.status, 403);

    let op_self_try = send_http(
        addr,
        "POST",
        &format!("/posts/{op_id}/solution"),
        Some(&alice_cookie),
        &[],
        Some(&format!("csrf_token={alice_csrf}")),
    )
    .await;
    assert_eq!(op_self_try.status, 403);

    // Thread author marks reply1 as the accepted solution.
    let mark_res = send_http(
        addr,
        "POST",
        &format!("/posts/{}/solution", reply1.id),
        Some(&alice_cookie),
        &[],
        Some(&format!("csrf_token={alice_csrf}")),
    )
    .await;
    assert_eq!(mark_res.status, 303);
    assert_eq!(
        mark_res.header("location"),
        Some(format!("/posts/{}", reply1.id).as_str())
    );

    // Solved thread switches to QAPage JSON-LD with acceptedAnswer + suggestedAnswer and displays solved UI.
    let solved = send_http(
        addr,
        "GET",
        &thread_path,
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(solved.status, 200);
    assert!(solved.body.contains("meta-pill-solved"));
    assert!(solved.body.contains("Jump to solution"));
    assert!(solved.body.contains("Accepted solution"));
    assert!(solved.body.contains("is-solution"));
    assert!(json_ld_schema(&solved.body, "DiscussionForumPosting").is_none());
    let qa = json_ld_schema(&solved.body, "QAPage").unwrap();
    assert_eq!(qa["mainEntity"]["@type"], "Question");
    assert_eq!(
        qa["mainEntity"]["name"],
        "How do I enable trackpad gestures?"
    );
    assert_eq!(qa["mainEntity"]["answerCount"], 2);
    assert_eq!(qa["mainEntity"]["acceptedAnswer"]["@type"], "Answer");
    assert_eq!(
        qa["mainEntity"]["acceptedAnswer"]["text"],
        "Open Preferences and toggle Trackpad Bridge."
    );
    assert_eq!(
        qa["mainEntity"]["acceptedAnswer"]["url"],
        format!("http://qa.example.test{thread_path}#post-{}", reply1.id)
    );
    assert_eq!(
        qa["mainEntity"]["suggestedAnswer"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        qa["mainEntity"]["suggestedAnswer"][0]["text"],
        "You can also restart the helper daemon."
    );
    assert_eq!(
        qa["mainEntity"]["suggestedAnswer"][0]["url"],
        format!("http://qa.example.test{thread_path}#post-{}", reply2.id)
    );

    // Forum page displays Solved badge, status=solved filter, and per-forum RSS discovery link.
    let forum_page = send_http(
        addr,
        "GET",
        &format!("/forums/support-desk.{public_forum}/?status=solved"),
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(forum_page.status, 200);
    assert!(forum_page
        .body
        .contains("How do I enable trackpad gestures?"));
    assert!(forum_page.body.contains("meta-pill-solved"));
    assert!(forum_page.body.contains(&format!(
        "href=\"/forums/support-desk.{public_forum}/rss.xml\""
    )));

    // Per-forum RSS: public succeeds, stale slug redirects 308, private staff forum returns 404.
    let forum_rss = send_http(
        addr,
        "GET",
        &format!("/forums/support-desk.{public_forum}/rss.xml"),
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(forum_rss.status, 200);
    assert!(forum_rss
        .header("content-type")
        .unwrap_or_default()
        .contains("application/rss+xml"));
    assert!(forum_rss
        .body
        .contains("<title>How do I enable trackpad gestures?</title>"));
    assert!(!forum_rss.body.contains("Internal Staff Topic"));

    let wrong_slug_rss = send_http(
        addr,
        "GET",
        &format!("/forums/old-slug.{public_forum}/rss.xml"),
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(wrong_slug_rss.status, 308);
    assert_eq!(
        wrong_slug_rss.header("location"),
        Some(format!("/forums/support-desk.{public_forum}/rss.xml").as_str())
    );

    let staff_rss = send_http(
        addr,
        "GET",
        &format!("/forums/staff-notes.{staff_forum}/rss.xml"),
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert_eq!(staff_rss.status, 404);

    // Locked thread blocks OP from toggling solution, while admin still can unmark -> reverts to DiscussionForumPosting.
    db.toggle_thread_lock(tid, 1).unwrap();
    let op_locked = send_http(
        addr,
        "POST",
        &format!("/posts/{}/solution", reply1.id),
        Some(&alice_cookie),
        &[],
        Some(&format!("csrf_token={alice_csrf}")),
    )
    .await;
    assert_eq!(op_locked.status, 403);

    let admin_unmark = send_http(
        addr,
        "POST",
        &format!("/posts/{}/solution", reply1.id),
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}")),
    )
    .await;
    assert_eq!(admin_unmark.status, 303);

    let unmarked = send_http(
        addr,
        "GET",
        &thread_path,
        None,
        &[("Host", "qa.example.test")],
        None,
    )
    .await;
    assert!(json_ld_schema(&unmarked.body, "QAPage").is_none());
    assert!(json_ld_schema(&unmarked.body, "DiscussionForumPosting").is_some());

    let _ = std::fs::remove_dir_all(&uploads_dir);
}

#[tokio::test]
async fn admin_mail_log_retention_and_clear_enforce_auth_and_prune_expired_logs() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin(
        "admin",
        "admin@example.test",
        "Hawk-River-Lantern-Quartz!37",
    )
    .unwrap();
    db.register_user(
        "member",
        "member@example.test",
        "Hawk-River-Lantern-Quartz!37",
    )
    .unwrap();
    db.record_mail_log("test_email", "fresh@example.test", "resend", "sent", "");
    let addr = spawn_app(AppState::new(db.clone())).await;

    let (member_cookie, member_csrf, _) =
        login_session(&db, "member", "Hawk-River-Lantern-Quartz!37");
    let denied_retention = send_http(
        addr,
        "POST",
        "/admin/email/logs/retention",
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}&retention_days=7")),
    )
    .await;
    assert_eq!(denied_retention.status, 403);
    assert_eq!(db.mail_settings().log_retention_days, 30);

    let denied_clear = send_http(
        addr,
        "POST",
        "/admin/email/logs/clear",
        Some(&member_cookie),
        &[],
        Some(&format!("csrf_token={member_csrf}")),
    )
    .await;
    assert_eq!(denied_clear.status, 403);
    assert_eq!(db.list_recent_mail_logs(20).unwrap().len(), 1);

    let (admin_cookie, admin_csrf, _) = login_session(&db, "admin", "Hawk-River-Lantern-Quartz!37");

    let logs_page = send_http(
        addr,
        "GET",
        "/admin/settings/email/logs",
        Some(&admin_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(logs_page.status, 200);
    assert!(logs_page.body.contains("fresh@example.test"));
    assert!(logs_page.body.contains("name=\"retention_days\""));

    let invalid_retention = send_http(
        addr,
        "POST",
        "/admin/email/logs/retention",
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&retention_days=999")),
    )
    .await;
    assert_eq!(invalid_retention.status, 303);
    assert_eq!(
        invalid_retention.header("location"),
        Some("/admin/settings/email/logs?err=mail_invalid")
    );
    assert_eq!(db.mail_settings().log_retention_days, 30);

    let save_retention = send_http(
        addr,
        "POST",
        "/admin/email/logs/retention",
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}&retention_days=7")),
    )
    .await;
    assert_eq!(save_retention.status, 303);
    assert_eq!(
        save_retention.header("location"),
        Some("/admin/settings/email/logs?notice=mail_log_retention_saved")
    );
    assert_eq!(db.mail_settings().log_retention_days, 7);

    let clear_logs = send_http(
        addr,
        "POST",
        "/admin/email/logs/clear",
        Some(&admin_cookie),
        &[],
        Some(&format!("csrf_token={admin_csrf}")),
    )
    .await;
    assert_eq!(clear_logs.status, 303);
    assert_eq!(
        clear_logs.header("location"),
        Some("/admin/settings/email/logs?notice=mail_logs_cleared")
    );
    assert!(db.list_recent_mail_logs(20).unwrap().is_empty());
}
