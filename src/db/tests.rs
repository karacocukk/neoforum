use super::{Db, MailSettingsUpdate, NodeInput, ProfileUpdate};
use crate::permissions::Actor;

#[test]
fn moderation_pin_lock_delete_and_audit_log_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    assert!(db
        .create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap());
    let cat_id = db.create_category("General", "General talk").unwrap();
    let (thread_id, slug) = db
        .create_thread(cat_id, 1, "First test thread", None, "Hello world", false)
        .unwrap();
    let reply = db.add_reply(thread_id, 1, "Second post").unwrap();

    let loc = db.get_post_location(reply.id, 1).unwrap().unwrap();
    assert_eq!(loc, (thread_id, slug.clone(), 2));

    let (_, pinned) = db.toggle_thread_pin(thread_id, 1).unwrap().unwrap();
    assert!(pinned);
    let (_, locked) = db.toggle_thread_lock(thread_id, 1).unwrap().unwrap();
    assert!(locked);
    assert_eq!(db.is_thread_locked(thread_id).unwrap(), Some(true));

    let del_post = db.delete_post(reply.id, 1).unwrap();
    assert_eq!(del_post, Some((thread_id, slug)));

    let del_thread = db.delete_thread(thread_id, 1).unwrap();
    assert!(del_thread.is_some());
    assert_eq!(db.is_thread_locked(thread_id).unwrap(), None);

    let logs = db.list_recent_audit_logs(10).unwrap();
    assert_eq!(logs.len(), 4);
    assert_eq!(logs[0].action, "delete_thread");
    assert_eq!(logs[1].action, "delete_post");
    assert_eq!(logs[2].action, "lock_thread");
    assert_eq!(logs[3].action, "pin_thread");
}

#[test]
fn thread_prefix_assignment_updates_thread_and_audit_log() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let cat_id = db.create_category("General", "General talk").unwrap();
    let (thread_id, slug) = db
        .create_thread(cat_id, 1, "Prefix test thread", None, "Hello world", false)
        .unwrap();

    let set = db
        .set_thread_prefix(thread_id, Some("Announcement"), "#123456", 1)
        .unwrap()
        .expect("thread exists");
    assert_eq!(set.0, slug);
    let (thread, _) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.prefix.as_deref(), Some("Announcement"));
    assert_eq!(thread.prefix_color, "#123456");

    let clear = db
        .set_thread_prefix(thread_id, None, "#1d5fa7", 1)
        .unwrap()
        .expect("thread exists");
    assert_eq!(clear.0, slug);
    let (thread, _) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.prefix, None);

    let logs = db.list_recent_audit_logs(10).unwrap();
    assert_eq!(logs[0].action, "clear_thread_prefix");
    assert_eq!(logs[1].action, "set_thread_prefix");
}

#[test]
fn recoverable_soft_delete_restore_and_purge_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("alice", "alice@example.com", "strong-pass-1234")
        .unwrap();
    let cat_id = db.create_category("General", "General talk").unwrap();
    let (thread_id, slug) = db
        .create_thread(
            cat_id,
            1,
            "Recoverable deletion thread",
            None,
            "Unique opening keyword alpha",
            false,
        )
        .unwrap();
    let reply = db
        .add_reply(thread_id, member_id, "Unique reply keyword beta")
        .unwrap();
    let guest = Actor::default();

    // Soft-delete reply: hidden from thread, search, and post counts, visible in staff trash
    assert!(db.delete_post(reply.id, member_id).unwrap().is_some());
    let (thread, posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.reply_count, 0);
    assert_eq!(posts.len(), 1);
    assert!(db.search_fts_for("beta", guest).unwrap().is_empty());
    assert_eq!(db.list_trashed_posts(10).unwrap().len(), 1);
    assert_eq!(
        db.get_user_profile_for("alice", guest)
            .unwrap()
            .unwrap()
            .0
            .post_count,
        0
    );

    // Restore reply: returns with original post_number and restores counters + search
    assert_eq!(
        db.restore_post(reply.id, 1).unwrap(),
        Some((thread_id, slug.clone()))
    );
    let (thread, posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert_eq!(thread.reply_count, 1);
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[1].post_number, 2);
    assert_eq!(db.search_fts_for("beta", guest).unwrap().len(), 1);
    assert_eq!(
        db.get_user_profile_for("alice", guest)
            .unwrap()
            .unwrap()
            .0
            .post_count,
        1
    );

    // Soft-delete thread: hidden from feeds, sitemap, search, and view checks; visible in trash
    assert!(db.delete_thread(thread_id, 1).unwrap().is_some());
    assert!(!db.can_view_thread(thread_id, guest).unwrap());
    assert!(db.get_thread_and_posts(thread_id, false).unwrap().is_none());
    assert!(db.list_trending_for(None, guest).unwrap().is_empty());
    assert!(db.list_public_sitemap_entries().unwrap().threads.is_empty());
    assert!(db.search_fts_for("alpha", guest).unwrap().is_empty());
    assert_eq!(db.list_trashed_threads(10).unwrap().len(), 1);

    // Restore thread: returns cleanly with original ID & slug and counters intact
    assert_eq!(
        db.restore_thread(thread_id, 1).unwrap(),
        Some((thread_id, slug))
    );
    assert!(db.can_view_thread(thread_id, guest).unwrap());
    assert_eq!(db.list_public_sitemap_entries().unwrap().threads.len(), 1);
    assert_eq!(db.search_fts_for("alpha", guest).unwrap().len(), 1);

    // Move back to trash and permanently purge (admin-only path)
    assert!(db.delete_thread(thread_id, 1).unwrap().is_some());
    assert!(db.purge_thread(thread_id, 1).unwrap());
    assert!(db.list_trashed_threads(10).unwrap().is_empty());
    assert!(db.restore_thread(thread_id, 1).unwrap().is_none());
}

#[test]
fn remember_me_controls_server_session_lifetime() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let session_only = db
        .login_user_with_persistence("admin", "strong-pass-1234", false)
        .unwrap()
        .unwrap();
    let persistent = db
        .login_user_with_persistence("admin", "strong-pass-1234", true)
        .unwrap()
        .unwrap();
    let conn = db.conn.lock().unwrap();
    let expiry = |token: &str| -> String {
        conn.query_row(
            "SELECT expires_at FROM user_sessions WHERE token = ?1",
            [token],
            |row| row.get(0),
        )
        .unwrap()
    };
    let session_expiry = chrono::DateTime::parse_from_rfc3339(&expiry(&session_only)).unwrap();
    let persistent_expiry = chrono::DateTime::parse_from_rfc3339(&expiry(&persistent)).unwrap();
    let difference = (persistent_expiry - session_expiry).num_hours();
    assert!((12 * 24..14 * 24).contains(&difference));
}

#[test]
fn turnstile_settings_roundtrip_through_forum_settings() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let mut settings = db.forum_extended_settings();
    settings.turnstile.site_key = "public-site-key".into();
    settings.turnstile.secret_key = "private-secret-key".into();
    settings.upload_max_kb = 4096;
    settings.upload_webp_enabled = true;
    settings.upload_max_dimension = 1600;

    db.save_extended_settings(1, &settings).unwrap();

    let saved = db.forum_extended_settings();
    assert_eq!(saved.turnstile.site_key, "public-site-key");
    assert_eq!(saved.turnstile.secret_key, "private-secret-key");
    assert!(saved.turnstile.is_enabled());
    assert_eq!(saved.upload_max_kb, 4096);
    assert!(saved.upload_webp_enabled);
    assert_eq!(saved.upload_max_dimension, 1600);
}

#[test]
fn profiles_bookmarks_and_report_queue_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("alice", "alice@example.com", "strong-pass-5678")
        .unwrap();
    let cat_id = db.create_category("Rust", "Rust talk").unwrap();
    let (thread_id, _) = db
        .create_thread(
            cat_id,
            member_id,
            "Async Axum tips",
            None,
            "Great post",
            false,
        )
        .unwrap();
    let reply = db.add_reply(thread_id, 1, "Thanks for sharing!").unwrap();

    db.update_user_signature(member_id, "Rust + SQLite fan")
        .unwrap();
    let (profile, threads, posts) = db.get_user_profile("alice").unwrap().unwrap();
    assert_eq!(profile.signature.as_deref(), Some("Rust + SQLite fan"));
    assert_eq!(threads.len(), 1);
    assert_eq!(posts.len(), 1);

    assert_eq!(db.toggle_bookmark(member_id, reply.id).unwrap(), Some(true));
    assert!(db
        .list_user_bookmarked_post_ids(member_id, thread_id)
        .unwrap()
        .contains(&reply.id));
    assert_eq!(db.list_user_bookmarks(member_id).unwrap().len(), 1);
    assert_eq!(
        db.toggle_bookmark(member_id, reply.id).unwrap(),
        Some(false)
    );
    assert!(db.list_user_bookmarks(member_id).unwrap().is_empty());

    assert!(db.create_post_report(reply.id, member_id, "spam").unwrap());
    let open = db.list_open_reports(10).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].post_id, reply.id);
    assert!(db.resolve_report(open[0].id, 1, "resolved").unwrap());
    assert!(db.list_open_reports(10).unwrap().is_empty());
}

#[test]
fn post_editing_moderator_role_and_banning_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("bob", "bob@example.com", "strong-pass-5678")
        .unwrap();
    let cat_id = db.create_category("General", "Talk").unwrap();
    let (thread_id, _) = db
        .create_thread(cat_id, member_id, "Edit me", None, "Original text", false)
        .unwrap();
    let (_, posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    let post_id = posts[0].id;

    assert!(db
        .update_post_body(post_id, member_id, "Updated text", false)
        .unwrap()
        .is_some());
    let (_, updated_posts) = db.get_thread_and_posts(thread_id, false).unwrap().unwrap();
    assert!(updated_posts[0].body_html.contains("Updated text"));
    assert!(updated_posts[0].edited_ago.is_some());

    // Login bob, then promote to moderator -> old session must be revoked
    let bob_token = db.login_user("bob", "strong-pass-5678").unwrap().unwrap();
    assert!(db.session_context(&bob_token).unwrap().is_some());
    assert!(db.set_user_moderator(member_id, 1, true).unwrap().is_some());
    assert!(db.session_context(&bob_token).unwrap().is_none());

    // Re-login as moderator, verify moderator flag, then ban -> session revoked & login blocked
    let mod_token = db.login_user("bob", "strong-pass-5678").unwrap().unwrap();
    let ctx = db.session_context(&mod_token).unwrap().unwrap();
    assert!(ctx.is_moderator);
    assert!(db
        .set_user_banned(member_id, 1, true, true)
        .unwrap()
        .is_some());
    assert!(db.session_context(&mod_token).unwrap().is_none());
    assert!(db.login_user("bob", "strong-pass-5678").unwrap().is_none());
}

#[test]
fn node_tree_hierarchy_ordering_and_cycle_guard_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let cat_apple = db
        .create_node(
            1,
            &NodeInput {
                node_type: "category",
                parent_id: None,
                name: "Apple World",
                custom_slug: None,
                description: "Apple devices",
                sort_order: Some(10),
                display_in_list: true,
                allow_posting: false,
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
    let forum_iphone = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(cat_apple),
                name: "iPhone",
                custom_slug: None,
                description: "iPhone discussion",
                sort_order: Some(10),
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
    let sub_accessories = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(forum_iphone),
                name: "iPhone Accessories",
                custom_slug: None,
                description: "Cases and chargers",
                sort_order: Some(10),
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

    let tree = db.list_categories().unwrap();
    assert_eq!(tree.len(), 3);
    assert_eq!(tree[0].depth, 0);
    assert_eq!(tree[1].depth, 1);
    assert_eq!(tree[1].subforums.len(), 1);
    assert_eq!(tree[2].depth, 2);

    // Categories cannot hold threads directly; forums can
    assert!(!db.can_post_in_category(cat_apple, false).unwrap());
    assert!(db.can_post_in_category(forum_iphone, false).unwrap());

    // Cycle prevention: moving Apple World under iPhone Accessories must fail
    let cycle = db
        .update_node(
            1,
            cat_apple,
            &NodeInput {
                node_type: "category",
                parent_id: Some(sub_accessories),
                name: "Apple World",
                custom_slug: None,
                description: "Apple devices",
                sort_order: Some(10),
                display_in_list: true,
                allow_posting: false,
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
    assert_eq!(cycle, Err("cycle"));

    // Forum groups structure for /forums
    let groups = db.list_forum_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].category.as_ref().unwrap().id, cat_apple);
    assert_eq!(groups[0].forums.len(), 1);
    assert_eq!(groups[0].forums[0].subforums.len(), 1);
}

#[test]
fn account_profile_email_password_and_other_sessions_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let uid = db
        .register_user("kara", "kara@example.com", "initial-pass-1234")
        .unwrap();

    db.update_user_profile(
        uid,
        &ProfileUpdate {
            new_avatar_url: Some("/static/uploads/avatar-2.png"),
            clear_avatar: false,
            bio: "Rust forum builder",
            location: "Istanbul",
            website: "https://example.com",
            signature: "Built with NeoForum",
        },
    )
    .unwrap();
    let p = db.get_account_profile(uid).unwrap().unwrap();
    assert_eq!(p.avatar_url, "/static/uploads/avatar-2.png");
    assert_eq!(p.bio, "Rust forum builder");
    assert_eq!(p.location, "Istanbul");
    assert_eq!(p.website, "https://example.com");
    assert_eq!(p.signature.as_deref(), Some("Built with NeoForum"));

    // Wrong password blocks email change; right password updates email
    assert_eq!(
        db.update_user_email(uid, "wrong-password", "new@example.com")
            .unwrap(),
        Err("wrong_password")
    );
    assert_eq!(
        db.update_user_email(uid, "initial-pass-1234", "new@example.com")
            .unwrap(),
        Ok(())
    );

    // Two sessions: changing password keeps current session and revokes other session
    let tok1 = db.login_user("kara", "initial-pass-1234").unwrap().unwrap();
    let tok2 = db.login_user("kara", "initial-pass-1234").unwrap().unwrap();
    assert_eq!(
        db.change_user_password(uid, &tok1, "initial-pass-1234", "brand-new-pass-9999")
            .unwrap(),
        Ok(())
    );
    assert!(db.session_context(&tok1).unwrap().is_some());
    assert!(db.session_context(&tok2).unwrap().is_none());
    assert!(db
        .login_user("kara", "brand-new-pass-9999")
        .unwrap()
        .is_some());
}

#[test]
fn mail_settings_templates_logs_and_auth_tokens_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let uid = db
        .register_user("alice", "alice@example.com", "initial-pass-1234")
        .unwrap();

    assert!(db.is_user_email_verified(1).unwrap());
    assert!(!db.is_user_email_verified(uid).unwrap());

    // Update mail settings with Resend key, then update again with empty key -> secret must persist
    db.update_mail_settings(
        1,
        &MailSettingsUpdate {
            site_base_url: "https://forum.example.com/",
            provider: "resend",
            from_name: "My Community",
            from_email: "noreply@example.com",
            reply_to: "help@example.com",
            smtp_host: "smtp.example.com",
            smtp_port: 587,
            smtp_security: "starttls",
            smtp_username: "mailer",
            smtp_password: "smtp-secret-password",
            clear_smtp_password: false,
            api_key: "re_test_123456",
            clear_api_key: false,
            mailgun_domain: "mg.example.com",
            mailgun_region: "eu",
            postmark_stream: "outbound",
            require_email_verification: true,
            send_welcome_email: true,
            send_followed_reply_emails: true,
        },
    )
    .unwrap();
    let ms = db.mail_settings();
    assert_eq!(ms.site_base_url, "https://forum.example.com");
    assert_eq!(ms.provider, "resend");
    assert_eq!(ms.api_key, "re_test_123456");
    assert_eq!(ms.saved_api_providers, vec!["resend".to_string()]);
    assert_eq!(ms.mailgun_domain, "mg.example.com");
    assert_eq!(ms.mailgun_region, "eu");
    assert!(ms.require_email_verification);

    db.update_mail_settings(
        1,
        &MailSettingsUpdate {
            site_base_url: "https://forum.example.com",
            provider: "resend",
            from_name: "My Community",
            from_email: "noreply@example.com",
            reply_to: "",
            smtp_host: "smtp.example.com",
            smtp_port: 587,
            smtp_security: "starttls",
            smtp_username: "mailer",
            smtp_password: "",
            clear_smtp_password: false,
            api_key: "",
            clear_api_key: false,
            mailgun_domain: "mg.example.com",
            mailgun_region: "eu",
            postmark_stream: "outbound",
            require_email_verification: true,
            send_welcome_email: false,
            send_followed_reply_emails: false,
        },
    )
    .unwrap();
    assert_eq!(db.mail_settings().api_key, "re_test_123456");

    // Switching to Mailgun isolates API secrets per provider
    db.update_mail_settings(
        1,
        &MailSettingsUpdate {
            site_base_url: "https://forum.example.com",
            provider: "mailgun",
            from_name: "My Community",
            from_email: "noreply@example.com",
            reply_to: "",
            smtp_host: "smtp.example.com",
            smtp_port: 587,
            smtp_security: "starttls",
            smtp_username: "mailer",
            smtp_password: "",
            clear_smtp_password: false,
            api_key: "key-mailgun-secret",
            clear_api_key: false,
            mailgun_domain: "mg.example.com",
            mailgun_region: "eu",
            postmark_stream: "",
            require_email_verification: true,
            send_welcome_email: false,
            send_followed_reply_emails: false,
        },
    )
    .unwrap();
    let mg = db.mail_settings();
    assert_eq!(mg.provider, "mailgun");
    assert_eq!(mg.api_key, "key-mailgun-secret");
    assert!(mg.saved_api_providers.contains(&"resend".to_string()));
    assert!(mg.saved_api_providers.contains(&"mailgun".to_string()));

    // Custom HTML email template save & reset
    assert_eq!(db.list_email_templates().unwrap().len(), 5);
    assert!(db
        .save_email_template(
            1,
            "password_reset",
            "Custom Subject {{username}}",
            "<html><body>Custom {{action_url}}</body></html>",
            ""
        )
        .unwrap());
    let saved = db.get_email_template("password_reset").unwrap();
    assert_eq!(saved.subject, "Custom Subject {{username}}");
    assert!(db.reset_email_template(1, "password_reset").unwrap());
    let reset = db.get_email_template("password_reset").unwrap();
    assert_ne!(reset.subject, "Custom Subject {{username}}");

    // Mail delivery log
    db.record_mail_log("test_email", "alice@example.com", "resend", "sent", "");
    assert_eq!(db.list_recent_mail_logs(10).unwrap().len(), 1);

    // Email verification token (single-use)
    let verify_tok = db.create_auth_token(uid, "email_verify", 1440).unwrap();
    assert_eq!(
        db.consume_email_verification_token(&verify_tok).unwrap(),
        Some("alice".to_string())
    );
    assert!(db.is_user_email_verified(uid).unwrap());
    assert_eq!(
        db.consume_email_verification_token(&verify_tok).unwrap(),
        None
    );

    // Password reset token revokes existing sessions and is single-use
    let sess = db
        .login_user("alice", "initial-pass-1234")
        .unwrap()
        .unwrap();
    let reset_tok = db.create_auth_token(uid, "password_reset", 30).unwrap();
    assert!(db
        .peek_valid_auth_token(&reset_tok, "password_reset")
        .unwrap()
        .is_some());
    assert_eq!(
        db.consume_password_reset_token(&reset_tok, "brand-new-secret-99")
            .unwrap(),
        Some("alice".to_string())
    );
    assert!(db.session_context(&sess).unwrap().is_none());
    assert!(db
        .login_user("alice", "brand-new-secret-99")
        .unwrap()
        .is_some());
    assert_eq!(
        db.consume_password_reset_token(&reset_tok, "another-pass-9999")
            .unwrap(),
        None
    );
}

#[test]
fn category_permissions_enforce_visibility_posting_replying_and_search() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let member_id = db
        .register_user("member", "member@example.com", "strong-pass-5678")
        .unwrap();

    let staff_cat = db
        .create_node(
            1,
            &NodeInput {
                node_type: "category",
                parent_id: None,
                name: "Staff Area",
                custom_slug: None,
                description: "Internal",
                sort_order: Some(10),
                display_in_list: true,
                allow_posting: false,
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
    let staff_forum = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: Some(staff_cat),
                name: "Mod Decisions",
                custom_slug: None,
                description: "Inherits staff visibility from parent",
                sort_order: Some(10),
                display_in_list: true,
                allow_posting: true,
                view_access: "everyone",
                post_access: "staff",
                reply_access: "staff",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();
    let ann_forum = db
        .create_node(
            1,
            &NodeInput {
                node_type: "forum",
                parent_id: None,
                name: "Announcements",
                custom_slug: None,
                description: "Staff starts threads, members can reply",
                sort_order: Some(20),
                display_in_list: true,
                allow_posting: false,
                view_access: "everyone",
                post_access: "staff",
                reply_access: "members",
                link_url: "",
                subnav_enabled: false,
                subnav_label: "",
                subnav_order: 0,
            },
        )
        .unwrap();

    let (secret_tid, _) = db
        .create_thread(
            staff_forum,
            1,
            "Classified Roadmap Secret",
            None,
            "Internal staff discussion",
            false,
        )
        .unwrap();
    let (ann_tid, _) = db
        .create_thread(ann_forum, 1, "Public Release v1.0", None, "Welcome!", false)
        .unwrap();

    let guest = Actor::default();
    let member = Actor {
        user_id: Some(member_id),
        is_admin: false,
        is_moderator: false,
        is_forum_moderator: false,
        is_banned: false,
    };
    let admin = Actor {
        user_id: Some(1),
        is_admin: true,
        is_moderator: false,
        is_forum_moderator: false,
        is_banned: false,
    };

    // Ancestor staff restriction cascades to child forum
    assert!(!db.can_view_category(staff_forum, guest).unwrap());
    assert!(!db.can_view_category(staff_forum, member).unwrap());
    assert!(db.can_view_category(staff_forum, admin).unwrap());

    // Search and trending never leak restricted threads
    assert!(db.search_fts_for("Classified", member).unwrap().is_empty());
    assert_eq!(db.search_fts_for("Classified", admin).unwrap().len(), 1);
    assert_eq!(db.list_trending_for(None, member).unwrap().len(), 1);
    assert_eq!(db.list_trending_for(None, admin).unwrap().len(), 2);

    // Announcements: member can view and reply, cannot create threads
    assert!(db.can_view_category(ann_forum, guest).unwrap());
    assert!(!db.can_post_in_category_for(ann_forum, member).unwrap());
    assert!(db.can_post_in_category_for(ann_forum, admin).unwrap());
    assert_eq!(
        db.can_reply_in_thread_for(ann_tid, member).unwrap(),
        Some((true, true))
    );
    assert_eq!(
        db.can_reply_in_thread_for(secret_tid, member).unwrap(),
        Some((false, false))
    );
}

#[test]
fn per_user_reactions_toggle_and_switch_cleanly() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let uid2 = db
        .register_user("member2", "member2@example.com", "StrongPass1234")
        .unwrap();
    let cat_id = db.create_category("General", "General forum").unwrap();
    let (tid, _) = db
        .create_thread(cat_id, 1, "Reaction Test", None, "Hello world", false)
        .unwrap();
    let (_, posts) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    let pid = posts[0].id;

    let count_of = |list: &[crate::models::ReactionCount], k: &str| -> i64 {
        list.iter()
            .find(|r| r.kind == k)
            .map(|r| r.count)
            .unwrap_or(0)
    };

    // First click adds 1 like
    let r1 = db.react_to_post(pid, 1, "like").unwrap();
    assert_eq!(count_of(&r1, "like"), 1);

    // Switching to love moves the reaction without inflating total
    let r2 = db.react_to_post(pid, 1, "love").unwrap();
    assert_eq!(count_of(&r2, "like"), 0);
    assert_eq!(count_of(&r2, "love"), 1);

    // Second user reacting adds independently
    let r3 = db.react_to_post(pid, uid2, "love").unwrap();
    assert_eq!(count_of(&r3, "love"), 2);

    // Clicking love again as user 1 toggles it off
    let r4 = db.react_to_post(pid, 1, "love").unwrap();
    assert_eq!(count_of(&r4, "love"), 1);
}

#[test]
fn followed_reply_emails_throttle_until_read_and_support_unsubscribe() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let follower_id = db
        .register_user("follower", "follower@example.com", "StrongPass1234")
        .unwrap();
    let replier_id = db
        .register_user("replier", "replier@example.com", "StrongPass1234")
        .unwrap();
    let cat_id = db.create_category("General", "General forum").unwrap();
    let (tid1, _) = db
        .create_thread(cat_id, 1, "First Thread", None, "Opening post", false)
        .unwrap();
    let (tid2, _) = db
        .create_thread(cat_id, 1, "Second Thread", None, "Opening post 2", false)
        .unwrap();

    db.toggle_thread_follow(follower_id, tid1).unwrap();
    db.toggle_thread_follow(follower_id, tid2).unwrap();

    // First reply targets the follower and mints a durable unsubscribe token
    let first = db
        .collect_followed_reply_email_targets(tid1, replier_id, false)
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].user_id, follower_id);
    let unsub_token = first[0].unsub_token.clone();
    assert!(unsub_token.len() >= 32);

    // Second reply before follower revisits is throttled
    let second = db
        .collect_followed_reply_email_targets(tid1, replier_id, false)
        .unwrap();
    assert!(second.is_empty());

    // After follower visits (marks thread read), next reply triggers one more email
    db.mark_thread_read(follower_id, tid1).unwrap();
    let third = db
        .collect_followed_reply_email_targets(tid1, replier_id, false)
        .unwrap();
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].unsub_token, unsub_token);

    // Read-only lookup does not mutate follow or opt-in state
    let info = db
        .lookup_unsub_token_info(&unsub_token, Some(tid1))
        .unwrap();
    assert_eq!(
        info,
        Some(("follower".to_string(), Some("First Thread".to_string())))
    );
    assert!(db.is_thread_followed(follower_id, tid1).unwrap());

    // Unsubscribing a single thread removes only that thread follow
    let unsub_one = db.unsubscribe_by_token(&unsub_token, Some(tid1)).unwrap();
    assert_eq!(unsub_one, Some(("follower".to_string(), true)));
    assert!(!db.is_thread_followed(follower_id, tid1).unwrap());
    assert!(db.is_thread_followed(follower_id, tid2).unwrap());

    // Global unsubscribe turns off email_followed_replies while keeping thread2 followed
    let unsub_all = db.unsubscribe_by_token(&unsub_token, None).unwrap();
    assert_eq!(unsub_all, Some(("follower".to_string(), false)));
    assert!(db.is_thread_followed(follower_id, tid2).unwrap());
    let after_opt_out = db
        .collect_followed_reply_email_targets(tid2, replier_id, false)
        .unwrap();
    assert!(after_opt_out.is_empty());
    let profile = db.get_account_profile(follower_id).unwrap().unwrap();
    assert!(!profile.email_followed_replies);

    // Re-enabling in account settings allows emails again
    db.set_user_email_followed_replies(follower_id, true)
        .unwrap();
    let reenabled = db
        .collect_followed_reply_email_targets(tid2, replier_id, false)
        .unwrap();
    assert_eq!(reenabled.len(), 1);
}

#[test]
fn trending_score_rewards_recent_activity_and_distinct_participants() {
    use super::threads::compute_trending_score;

    // Older thread revived by a recent reply beats an equally old stale thread
    let revived = compute_trending_score(5, 3, 2, 100, 720.0, 1.0);
    let stale = compute_trending_score(5, 3, 2, 100, 720.0, 720.0);
    assert!(revived > stale * 3.0);

    // Same reply count from 5 unique participants beats 2 people going back and forth
    let broad = compute_trending_score(5, 5, 0, 50, 12.0, 1.0);
    let narrow = compute_trending_score(5, 2, 0, 50, 12.0, 1.0);
    assert!(broad > narrow);

    // End-to-end DB ranking verifies COUNT(DISTINCT author_id)
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let u2 = db
        .register_user("alice", "alice@example.com", "StrongPass1234")
        .unwrap();
    let u3 = db
        .register_user("bob", "bob@example.com", "StrongPass1234")
        .unwrap();
    let u4 = db
        .register_user("carol", "carol@example.com", "StrongPass1234")
        .unwrap();
    let cat_id = db.create_category("General", "General forum").unwrap();

    let (narrow_tid, _) = db
        .create_thread(cat_id, 1, "Two-person chat", None, "Opening post", false)
        .unwrap();
    let (broad_tid, _) = db
        .create_thread(cat_id, 1, "Broad discussion", None, "Opening post", false)
        .unwrap();

    // 3 replies from the same second user
    db.add_reply(narrow_tid, u2, "Reply 1").unwrap();
    db.add_reply(narrow_tid, u2, "Reply 2").unwrap();
    db.add_reply(narrow_tid, u2, "Reply 3").unwrap();

    // 3 replies from 3 distinct users
    db.add_reply(broad_tid, u2, "Reply A").unwrap();
    db.add_reply(broad_tid, u3, "Reply B").unwrap();
    db.add_reply(broad_tid, u4, "Reply C").unwrap();

    let feed = db.list_trending_for(None, Actor::default()).unwrap();
    assert_eq!(feed.len(), 2);
    assert_eq!(feed[0].id, broad_tid);
    assert_eq!(feed[1].id, narrow_tid);
    assert!(feed[0].trending_score > feed[1].trending_score);
}

#[test]
fn view_tracker_deduplicates_24h_and_batches_flushes_to_sqlite() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let cat_id = db.create_category("General", "General forum").unwrap();
    let (tid1, _) = db
        .create_thread(cat_id, 1, "Thread One", None, "Opening post", false)
        .unwrap();
    let (tid2, _) = db
        .create_thread(cat_id, 1, "Thread Two", None, "Opening post", false)
        .unwrap();

    let tracker = super::ViewTracker::new();
    let t0 = 1_700_000_000i64;

    // First view counts; duplicate within 24h does not
    assert!(tracker.record_view(tid1, "viewer_a", t0));
    assert!(!tracker.record_view(tid1, "viewer_a", t0 + 60));
    assert!(tracker.record_view(tid1, "viewer_b", t0 + 120));
    assert!(tracker.record_view(tid2, "viewer_a", t0 + 120));

    // Pending views are buffered in RAM and not yet committed to SQLite
    assert_eq!(tracker.pending_count_for(tid1), 2);
    assert_eq!(tracker.pending_count_for(tid2), 1);
    let (before1, _) = db.get_thread_and_posts(tid1, false).unwrap().unwrap();
    assert_eq!(before1.view_count, 0);

    // Single batched flush persists both threads and clears memory deltas
    let updated = tracker.flush_to_db(&db).unwrap();
    assert_eq!(updated, 2);
    assert_eq!(tracker.pending_count_for(tid1), 0);
    assert_eq!(tracker.pending_count_for(tid2), 0);
    assert_eq!(tracker.flush_to_db(&db).unwrap(), 0);

    let (after1, _) = db.get_thread_and_posts(tid1, false).unwrap().unwrap();
    let (after2, _) = db.get_thread_and_posts(tid2, false).unwrap().unwrap();
    assert_eq!(after1.view_count, 2);
    assert_eq!(after2.view_count, 1);

    // Same viewer counts again after the 24-hour window expires
    assert!(tracker.record_view(tid1, "viewer_a", t0 + 24 * 60 * 60 + 61));
    assert_eq!(tracker.flush_to_db(&db).unwrap(), 1);
    let (after_window, _) = db.get_thread_and_posts(tid1, false).unwrap().unwrap();
    assert_eq!(after_window.view_count, 3);
}

#[test]
fn upgrades_schema_v16_to_current_without_losing_users_or_thread_follows() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let member_id = db
        .register_user("alice", "alice@example.com", "StrongPass5678")
        .unwrap();
    let category_id = db.create_category("General", "General forum").unwrap();
    let (thread_id, _) = db
        .create_thread(
            category_id,
            1,
            "Followed thread",
            Some("Guide"),
            "Opening post",
            false,
        )
        .unwrap();
    assert!(db.toggle_thread_follow(member_id, thread_id).unwrap());

    // Model the supported v16 schema: all current tables and data remain, but
    // the three columns introduced by migration 17 and its marker are absent.
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(
            "ALTER TABLE users DROP COLUMN email_followed_replies;
             ALTER TABLE users DROP COLUMN email_unsub_token;
             ALTER TABLE thread_follows DROP COLUMN last_emailed_at;
             DELETE FROM schema_migrations WHERE version = 17;",
        )
        .unwrap();
    }

    db.init_schema().unwrap();

    let conn = db.conn.lock().unwrap();
    let schema_version: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(schema_version, 24);
    let username_nocase_idx_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_users_username_nocase'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(username_nocase_idx_exists, 1);
    let forum_moderators_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'forum_moderators'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(forum_moderators_exists, 1);
    let thread_tags_exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'thread_tags'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(thread_tags_exists, 1);
    let thread_tag: String = conn
        .query_row(
            "SELECT tag FROM thread_tags WHERE thread_id = ?1",
            rusqlite::params![thread_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(thread_tag, "Guide");

    let (username, email_followed_replies, email_unsub_token): (String, i64, String) = conn
        .query_row(
            "SELECT username, email_followed_replies, email_unsub_token
             FROM users WHERE id = ?1",
            [member_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(username, "alice");
    assert_eq!(email_followed_replies, 1);
    assert!(email_unsub_token.is_empty());

    let (follow_count, last_emailed_at): (i64, Option<String>) = conn
        .query_row(
            "SELECT COUNT(*), MAX(last_emailed_at)
             FROM thread_follows WHERE user_id = ?1 AND thread_id = ?2",
            (member_id, thread_id),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(follow_count, 1);
    assert_eq!(last_emailed_at, None);
}

#[test]
fn repairs_a_missing_v17_column_even_when_the_migration_is_marked_applied() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();

    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch("ALTER TABLE users DROP COLUMN email_unsub_token")
            .unwrap();
    }

    db.init_schema().unwrap();

    let conn = db.conn.lock().unwrap();
    let (username, email_unsub_token): (String, String) = conn
        .query_row(
            "SELECT username, email_unsub_token FROM users WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(username, "admin");
    assert!(email_unsub_token.is_empty());
}

#[test]
fn accepted_solution_toggle_and_auto_clear_on_hide_or_delete() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "StrongPass1234")
        .unwrap();
    let forum_id = db.create_category("Support", "Help threads").unwrap();
    let (tid, _) = db
        .create_thread(
            forum_id,
            1,
            "How to tile windows?",
            None,
            "Need help",
            false,
        )
        .unwrap();
    let (_, posts) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    let op_id = posts[0].id;
    let r1 = db.add_reply(tid, 1, "First answer").unwrap();
    let r2 = db.add_reply(tid, 1, "Second answer").unwrap();

    // Opening post cannot be marked as solution.
    assert!(db.toggle_post_solution(op_id, 1).unwrap().is_none());

    // Mark r1, switch to r2, toggle r2 off.
    assert_eq!(
        db.toggle_post_solution(r1.id, 1).unwrap().map(|v| v.2),
        Some(true)
    );
    let (thread, _) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    assert_eq!(thread.accepted_post_id, Some(r1.id));

    assert_eq!(
        db.toggle_post_solution(r2.id, 1).unwrap().map(|v| v.2),
        Some(true)
    );
    let (thread, _) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    assert_eq!(thread.accepted_post_id, Some(r2.id));

    // Hiding the accepted answer automatically clears accepted_post_id.
    assert!(db.set_post_hidden(r2.id, 1, true).unwrap());
    let (thread, _) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    assert_eq!(thread.accepted_post_id, None);

    // Deleting the accepted answer automatically clears accepted_post_id.
    assert_eq!(
        db.toggle_post_solution(r1.id, 1).unwrap().map(|v| v.2),
        Some(true)
    );
    assert!(db.delete_post(r1.id, 1).unwrap().is_some());
    let (thread, _) = db.get_thread_and_posts(tid, false).unwrap().unwrap();
    assert_eq!(thread.accepted_post_id, None);
}

#[test]
fn passwords_are_stored_unmodified_with_argon2id_default_parameters() {
    let db = Db::open(":memory:").unwrap();
    let exact_password = "  Cedar Lantern River Quartz 94  ";
    let user_id = db
        .register_user("exactpass", "exact@example.test", exact_password)
        .unwrap();

    // Verify Argon2id v19 default parameters (m=19456 KiB, t=2, p=1) per ASVS V11.4.2.
    let stored_hash: String = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            rusqlite::params![user_id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        stored_hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "unexpected Argon2 hash prefix: {stored_hash}"
    );

    // Verify no trimming or case folding is applied (ASVS V6.2.8).
    assert!(db
        .login_user("exactpass", exact_password)
        .unwrap()
        .is_some());
    assert!(db
        .login_user("exactpass", exact_password.trim())
        .unwrap()
        .is_none());
    assert!(db
        .login_user("exactpass", &exact_password.to_lowercase())
        .unwrap()
        .is_none());
}

#[test]
fn mail_log_retention_prunes_expired_entries_and_manual_clear_audits() {
    let db = Db::open(":memory:").unwrap();
    db.create_first_admin("admin", "admin@example.test", "Cedar-Lantern-Quartz-94!")
        .unwrap();
    assert_eq!(db.mail_settings().log_retention_days, 30);

    // Insert an old 45-day log and a 10-day log directly, plus a fresh log via record_mail_log.
    let old_ts = (chrono::Utc::now() - chrono::Duration::days(45)).to_rfc3339();
    let mid_ts = (chrono::Utc::now() - chrono::Duration::days(10)).to_rfc3339();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO mail_logs (template_key, recipient, provider, status, error_message, created_at)
             VALUES ('welcome', 'old@example.test', 'resend', 'sent', '', ?1)",
            rusqlite::params![old_ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO mail_logs (template_key, recipient, provider, status, error_message, created_at)
             VALUES ('welcome', 'mid@example.test', 'resend', 'sent', '', ?1)",
            rusqlite::params![mid_ts],
        )
        .unwrap();
    }

    // Read-only listing already filters out entries older than 30 days.
    let visible = db.list_recent_mail_logs(20).unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].recipient, "mid@example.test");

    // Pruning deletes the 45-day row while keeping the 10-day row.
    assert_eq!(db.prune_expired_mail_logs().unwrap(), 1);

    // Recording a new log keeps both the 10-day and fresh logs under 30-day retention.
    db.record_mail_log("test_email", "fresh@example.test", "resend", "sent", "");
    assert_eq!(db.list_recent_mail_logs(20).unwrap().len(), 2);

    // Tightening retention to 7 days immediately prunes the 10-day log and records an audit entry.
    let pruned = db.update_mail_log_retention(1, 7).unwrap();
    assert_eq!(pruned, 1);
    assert_eq!(db.mail_settings().log_retention_days, 7);
    let remaining = db.list_recent_mail_logs(20).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].recipient, "fresh@example.test");

    // Manual clear deletes all remaining rows and records an audit entry.
    assert_eq!(db.clear_mail_logs(1).unwrap(), 1);
    assert!(db.list_recent_mail_logs(20).unwrap().is_empty());

    let logs = db.list_recent_audit_logs(20).unwrap();
    assert!(logs.iter().any(|l| l.action == "update_mail_log_retention"));
    assert!(logs.iter().any(|l| l.action == "clear_mail_logs"));
}

#[test]
fn link_approval_queue_and_clean_spam_user_work() {
    let db = Db::open(":memory:").expect("in-memory db");
    db.create_first_admin("admin", "admin@example.com", "strong-pass-1234")
        .unwrap();
    let cat_id = db.create_category("General", "General talk").unwrap();
    let spammer_id = db
        .register_user("luckywin", "spam@example.com", "strong-pass-1234")
        .unwrap();
    let clean_user_id = db
        .register_user("alice", "alice@example.com", "strong-pass-1234")
        .unwrap();

    // New user with external link should be held; internal link or plain text should not.
    assert!(db.should_hold_for_link_approval(
        spammer_id,
        false,
        "Play now https://luckywinz.dev/bonus",
        Some("https://getneotiler.com"),
    ));
    assert!(!db.should_hold_for_link_approval(
        spammer_id,
        false,
        "See https://getneotiler.com/macos-window-shortcuts",
        Some("https://getneotiler.com"),
    ));
    assert!(!db.should_hold_for_link_approval(
        1,
        true,
        "Admin link https://example.org",
        Some("https://getneotiler.com"),
    ));

    // Pending thread stays out of public listings, search, sitemap, RSS, and post counts.
    let (pending_tid, _) = db
        .create_thread_with_tags_pending(
            cat_id,
            spammer_id,
            "Luckywin casino bonus",
            &[],
            "Visit https://luckywinz.dev/bonus today",
            false,
            true,
        )
        .unwrap();
    assert_eq!(db.is_thread_pending(pending_tid).unwrap(), Some(true));
    assert_eq!(db.count_pending_approvals_scoped(None).unwrap(), 1);
    assert!(db
        .fetch_all_thread_summaries(Some("general"))
        .unwrap()
        .is_empty());
    assert!(db
        .search_fts_for("luckywinz", Actor::default())
        .unwrap()
        .is_empty());
    assert!(db.list_public_sitemap_entries().unwrap().threads.is_empty());
    assert!(db.list_public_rss_threads(10).unwrap().is_empty());
    assert_eq!(db.admin_dashboard_metrics().unwrap().pending_approvals, 1);
    assert_eq!(db.admin_dashboard_metrics().unwrap().total_threads, 0);

    // Approving makes it visible everywhere and increments post count.
    let pending = db.list_pending_posts_scoped(10, None).unwrap();
    assert_eq!(pending.len(), 1);
    assert!(db
        .approve_pending_post(pending[0].post_id, 1)
        .unwrap()
        .is_some());
    assert_eq!(db.is_thread_pending(pending_tid).unwrap(), Some(false));
    assert_eq!(db.count_pending_approvals_scoped(None).unwrap(), 0);
    assert_eq!(
        db.search_fts_for("luckywinz", Actor::default())
            .unwrap()
            .len(),
        1
    );

    // Normal user creates thread, then spammer drops a reply and we test edit hold loophole.
    let (clean_tid, _) = db
        .create_thread(
            cat_id,
            clean_user_id,
            "Real Mac discussion",
            None,
            "Great app",
            false,
        )
        .unwrap();
    let reply = db
        .add_reply_with_approval(clean_tid, spammer_id, "Clean reply first", false)
        .unwrap();
    assert!(db
        .update_post_body_with_approval(
            reply.id,
            spammer_id,
            "Edited with https://evil-casino.example",
            false,
            true,
        )
        .unwrap()
        .is_some());
    assert_eq!(db.count_pending_approvals_scoped(None).unwrap(), 1);

    // One-click clean_spam_user bans the spammer, revokes sessions, trashes thread & reply,
    // and leaves clean_user's thread intact.
    let (_, deleted_threads, deleted_posts) = db
        .clean_spam_user(spammer_id, 1, true)
        .unwrap()
        .expect("spammer cleaned");
    assert_eq!(deleted_threads, 1);
    assert_eq!(deleted_posts, 2);
    assert_eq!(db.count_pending_approvals_scoped(None).unwrap(), 0);
    assert_eq!(db.admin_dashboard_metrics().unwrap().total_threads, 1);
    assert_eq!(db.admin_dashboard_metrics().unwrap().banned_users, 1);
    assert!(db
        .list_recent_audit_logs(20)
        .unwrap()
        .iter()
        .any(|l| l.action == "clean_spam"));
}
