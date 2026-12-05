use neo_forum::{build_router, db::Db, AppState};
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
    body.split("<script type=\"application/ld+json\">")
        .skip(1)
        .filter_map(|script| {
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

    let legacy_guides = send_http(addr, "GET", "/wikipost?page=2", None, &[], None).await;
    assert_eq!(legacy_guides.status, 301);
    assert_eq!(legacy_guides.header("location"), Some("/guides?page=2"));
    let guides = send_http(addr, "GET", "/guides", Some(&sess_cookie), &[], None).await;
    assert_eq!(guides.status, 200);
    assert!(guides.body.contains("Guides"));

    // 6. GET /admin -> extract session CSRF token -> create category
    let admin_page = send_http(addr, "GET", "/admin", Some(&sess_cookie), &[], None).await;
    assert_eq!(admin_page.status, 200);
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
    assert!(thread_page.body.contains("loading=\"lazy\""));
    assert!(thread_page.body.contains("width=\"640\""));
    assert!(thread_page.body.contains("height=\"360\""));
    assert!(thread_page.body.contains("href=\"/forums/rust.1/\""));
    assert!(!thread_page
        .body
        .contains("href=\"/forums/rust.1/\" rel=\"noopener noreferrer ugc\""));
    assert!(!thread_page.body.contains(
        "href=\"http://seo.example.test/forums/rust.1/\" rel=\"noopener noreferrer ugc\""
    ));
    assert!(thread_page
        .body
        .contains("href=\"https://external.example/article\" rel=\"noopener noreferrer ugc\""));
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
    assert_eq!(
        zero_reply_schema["image"],
        "http://seo.example.test/static/img/neoforum-icon.png"
    );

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
    let page_two_schema = json_ld_schema(&page_two.body, "DiscussionForumPosting").unwrap();
    assert_eq!(page_two_schema["text"], opening.body_text);
    assert_eq!(page_two_schema["author"]["name"], "admin");
    assert_eq!(page_two_schema["datePublished"], opening.created_at_raw);
    assert_eq!(page_two_schema["commentCount"], 20);
    assert_eq!(page_two_schema["comment"].as_array().unwrap().len(), 1);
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
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&username=admin&email=admin%40example.com&password=StrongPass1234&password_confirm=StrongPass1234&csrf_token={pre_csrf}"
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
        ("https://getneotiler.com/", "NeoTiler"),
        ("https://getneotiler.com/blog", "Blog"),
        ("/social/popular", "Top"),
        ("/social/guides", "Guides"),
    ];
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
        .contains("href=\"/social/account\">Account</a>"));
    assert!(default_home
        .body
        .contains("href=\"/social/bookmarks\">Bookmarks</a>"));
    assert!(default_home
        .body
        .contains("href=\"/social/followed\">Following</a>"));
    assert!(default_home
        .body
        .contains("href=\"/social/u/admin#posts\">My posts</a>"));
    assert!(default_home.body.contains("action=\"/social/forums/read\""));
    let secondary_nav = default_home
        .body
        .split("<nav class=\"sub-nav\"")
        .nth(1)
        .and_then(|html| html.split("</nav>").next())
        .expect("category shortcut bar is rendered");
    assert!(!secondary_nav.contains("/social/bookmarks"));
    assert!(!secondary_nav.contains("/social/followed"));

    let settings_page = send_http(
        addr,
        "GET",
        "/social/admin/settings",
        Some(&sess_cookie),
        &[],
        None,
    )
    .await;
    assert_eq!(settings_page.status, 200);
    assert!(settings_page.body.contains("Site navigation"));
    let settings_csrf = extract_hidden_csrf(&settings_page.body);
    let settings_body = format!(
        "forum_name=NeoTiler+Community&forum_logo_url=&language=en&homepage_content=forums&nav_show_trending_present=1&nav_show_forums_present=1&custom_nav_links_present=1&custom_nav_label_0=Docs&custom_nav_url_0=https%3A%2F%2Fexample.com%2Fdocs&custom_nav_new_tab_0=1&custom_nav_label_1=About&custom_nav_url_1=%2Fabout&csrf_token={settings_csrf}"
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
        Some("/social/admin/settings?err=invalid_navigation")
    );
    let invalid_notice = send_http(
        addr,
        "GET",
        "/social/admin/settings?err=invalid_navigation",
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
    assert_eq!(
        subpath_posting_schema["image"],
        "http://getneotiler.com/social/static/img/neoforum-icon.png"
    );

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
}
