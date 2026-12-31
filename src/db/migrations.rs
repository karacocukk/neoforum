use super::Db;
use chrono::Utc;
use rusqlite::{params, Connection, Result};

impl Db {
    pub(super) fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                email TEXT UNIQUE COLLATE NOCASE,
                password_hash TEXT,
                is_admin INTEGER NOT NULL DEFAULT 0,
                is_moderator INTEGER NOT NULL DEFAULT 0,
                is_banned INTEGER NOT NULL DEFAULT 0,
                initials TEXT NOT NULL,
                avatar_color TEXT NOT NULL,
                role_label TEXT NOT NULL DEFAULT 'Member',
                signature TEXT,
                post_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                slug TEXT NOT NULL UNIQUE,
                description TEXT NOT NULL,
                icon TEXT NOT NULL,
                accent_color TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS threads (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                category_id INTEGER NOT NULL REFERENCES categories(id),
                author_id INTEGER NOT NULL REFERENCES users(id),
                title TEXT NOT NULL,
                slug TEXT NOT NULL,
                prefix TEXT,
                prefix_color TEXT NOT NULL DEFAULT '#1d5fa7',
                view_count INTEGER NOT NULL DEFAULT 0,
                reply_count INTEGER NOT NULL DEFAULT 0,
                reaction_count INTEGER NOT NULL DEFAULT 0,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_locked INTEGER NOT NULL DEFAULT 0,
                is_wiki INTEGER NOT NULL DEFAULT 0,
                pending_approval INTEGER NOT NULL DEFAULT 0,
                accepted_post_id INTEGER,
                created_at TEXT NOT NULL,
                last_post_at TEXT NOT NULL,
                last_poster_id INTEGER NOT NULL REFERENCES users(id)
            );

            CREATE TABLE IF NOT EXISTS posts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                author_id INTEGER NOT NULL REFERENCES users(id),
                post_number INTEGER NOT NULL,
                body_md TEXT NOT NULL,
                body_html TEXT NOT NULL,
                created_at TEXT NOT NULL,
                edited_at TEXT,
                is_hidden INTEGER NOT NULL DEFAULT 0,
                pending_approval INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS thread_views (
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                viewer_hash TEXT NOT NULL,
                last_viewed_at INTEGER NOT NULL,
                PRIMARY KEY (thread_id, viewer_hash)
            );

            CREATE INDEX IF NOT EXISTS idx_thread_views_last_viewed
                ON thread_views(last_viewed_at);

            CREATE TABLE IF NOT EXISTS post_reactions (
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                count INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (post_id, kind)
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS threads_fts USING fts5(
                thread_id UNINDEXED,
                title,
                body,
                tokenize = 'unicode61'
            );

            CREATE INDEX IF NOT EXISTS idx_threads_cat ON threads(category_id);
            CREATE INDEX IF NOT EXISTS idx_threads_last_post ON threads(last_post_at DESC);
            CREATE INDEX IF NOT EXISTS idx_posts_thread ON posts(thread_id, post_number);

            CREATE TABLE IF NOT EXISTS forum_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS forum_admins (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER REFERENCES users(id),
                username TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS admin_sessions (
                token TEXT PRIMARY KEY,
                admin_id INTEGER NOT NULL REFERENCES forum_admins(id) ON DELETE CASCADE,
                csrf_token TEXT NOT NULL DEFAULT '',
                expires_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_sessions (
                token TEXT PRIMARY KEY,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                csrf_token TEXT NOT NULL,
                expires_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS moderation_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                actor_id INTEGER NOT NULL REFERENCES users(id),
                action TEXT NOT NULL,
                target_type TEXT NOT NULL,
                target_id INTEGER NOT NULL,
                details TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_mod_logs_created ON moderation_logs(created_at DESC);

            CREATE TABLE IF NOT EXISTS post_bookmarks (
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                created_at TEXT NOT NULL,
                PRIMARY KEY (user_id, post_id)
            );

            CREATE TABLE IF NOT EXISTS user_notifications (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                actor_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                created_at TEXT NOT NULL,
                read_at TEXT,
                UNIQUE(user_id, actor_id, post_id, kind)
            );
            CREATE INDEX IF NOT EXISTS idx_notifications_user_unread ON user_notifications(user_id, read_at, created_at DESC);

            CREATE TABLE IF NOT EXISTS thread_follows (
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                created_at TEXT NOT NULL,
                PRIMARY KEY(user_id, thread_id)
            );

            CREATE TABLE IF NOT EXISTS forum_read_state (
                user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
                read_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS thread_read_state (
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                read_at TEXT NOT NULL,
                PRIMARY KEY(user_id,thread_id)
            );

            CREATE TABLE IF NOT EXISTS user_mutes (
                user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
                moderator_id INTEGER NOT NULL REFERENCES users(id),
                reason TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                expires_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_drafts (
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                body_md TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL,
                PRIMARY KEY(user_id,thread_id)
            );

            CREATE TABLE IF NOT EXISTS post_reports (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                reporter_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                reason TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'open',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_reports_status ON post_reports(status, created_at DESC);

            CREATE TABLE IF NOT EXISTS email_templates (
                key TEXT PRIMARY KEY,
                subject TEXT NOT NULL,
                html_body TEXT NOT NULL,
                text_body TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS auth_tokens (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                purpose TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                expires_at TEXT NOT NULL,
                used_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_auth_tokens_user ON auth_tokens(user_id, purpose);
            CREATE INDEX IF NOT EXISTS idx_auth_tokens_exp ON auth_tokens(expires_at);

            CREATE TABLE IF NOT EXISTS mail_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                template_key TEXT NOT NULL,
                recipient TEXT NOT NULL,
                provider TEXT NOT NULL,
                status TEXT NOT NULL,
                error_message TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_mail_logs_created ON mail_logs(created_at DESC);

            INSERT OR IGNORE INTO forum_settings (key, value) VALUES
                ('forum_name', 'NeoForum'), ('forum_logo_url', ''), ('forum_language', 'en'),
                ('homepage_title', 'Yeni nesil forum'), ('homepage_content', 'latest');
            ",
        )?;
        let _ = conn.execute(
            "ALTER TABLE threads ADD COLUMN is_locked INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE admin_sessions ADD COLUMN csrf_token TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE forum_admins ADD COLUMN user_id INTEGER REFERENCES users(id)",
            [],
        );
        // Lightweight migration for existing DB files without signature column
        let _ = conn.execute("ALTER TABLE users ADD COLUMN signature TEXT", []);
        let _ = conn.execute("ALTER TABLE users ADD COLUMN email TEXT", []);
        let _ = conn.execute("ALTER TABLE users ADD COLUMN password_hash TEXT", []);
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN is_moderator INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN is_banned INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute("ALTER TABLE posts ADD COLUMN edited_at TEXT", []);
        let _ = conn.execute(
            "ALTER TABLE posts ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN avatar_url TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN bio TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN location TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE users ADD COLUMN website TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute("ALTER TABLE users ADD COLUMN email_verified_at TEXT", []);
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN parent_id INTEGER REFERENCES categories(id) ON DELETE SET NULL",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN node_type TEXT NOT NULL DEFAULT 'forum'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN display_in_list INTEGER NOT NULL DEFAULT 1",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN allow_posting INTEGER NOT NULL DEFAULT 1",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN view_access TEXT NOT NULL DEFAULT 'everyone'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN post_access TEXT NOT NULL DEFAULT 'members'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN reply_access TEXT NOT NULL DEFAULT 'members'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE categories ADD COLUMN link_url TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_categories_parent ON categories(parent_id, sort_order)",
            [],
        );
        let _ = conn.execute(
            "UPDATE categories SET post_access = 'staff' WHERE node_type = 'forum' AND allow_posting = 0 AND post_access = 'members'",
            [],
        );
        let _ = conn.execute(
            "UPDATE users SET email_verified_at = created_at WHERE is_admin = 1 AND email_verified_at IS NULL",
            [],
        );
        let _ = conn.execute(
            "UPDATE users SET is_admin = 1, password_hash = (SELECT password_hash FROM forum_admins WHERE user_id = users.id) WHERE id IN (SELECT user_id FROM forum_admins WHERE user_id IS NOT NULL)",
            [],
        );
        conn.execute(
            "CREATE TABLE IF NOT EXISTS post_user_reactions (
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (post_id, user_id)
            )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_post_user_reactions_post ON post_user_reactions(post_id)",
            [],
        )?;
        conn.execute("CREATE UNIQUE INDEX IF NOT EXISTS idx_single_forum_admin ON users(is_admin) WHERE is_admin = 1", [])?;
        apply_versioned_migrations(&conn)?;
        Ok(())
    }
}

fn apply_versioned_migrations(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;
    let migrations: &[(i64, &str)] = &[
        (1, "initial_core_forum_schema"),
        (2, "accounts_sessions_and_forum_settings"),
        (3, "moderation_bookmarks_reports_and_roles"),
        (4, "hierarchical_node_tree"),
        (5, "user_profile_avatar_and_account_settings"),
        (6, "mail_system_tokens_and_node_permissions"),
        (7, "per_user_post_reactions"),
        (8, "notifications_and_thread_follows"),
        (9, "post_moderation_visibility"),
        (10, "temporary_user_mutes"),
        (11, "per_thread_reply_drafts"),
        (12, "deduplicated_thread_views"),
        (13, "homepage_content_and_title_settings"),
        (14, "collapse_duplicate_reply_quote_notifications"),
        (15, "category_subnav_shortcuts"),
        (16, "recoverable_soft_delete_trash"),
        (17, "followed_thread_email_notifications"),
        (18, "forum_scoped_moderators"),
        (19, "thread_tags"),
        (20, "tag_descriptions"),
        (21, "tag_colors"),
        (22, "case_insensitive_unique_usernames"),
        (23, "thread_accepted_answer"),
        (24, "spam_protection_approval_queue"),
    ];
    let now = Utc::now().to_rfc3339();
    for &(version, name) in migrations {
        let already_applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?1)",
            params![version],
            |row| row.get(0),
        )?;
        if version == 14 && !already_applied {
            conn.execute(
                "DELETE FROM user_notifications
                 WHERE kind='reply'
                   AND EXISTS (
                       SELECT 1 FROM user_notifications AS quoted
                       WHERE quoted.user_id=user_notifications.user_id
                         AND quoted.actor_id=user_notifications.actor_id
                         AND quoted.post_id=user_notifications.post_id
                         AND quoted.kind='quote'
                   )",
                [],
            )?;
        }
        if version == 15 && !already_applied {
            let _ = conn.execute(
                "ALTER TABLE categories ADD COLUMN subnav_enabled INTEGER NOT NULL DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE categories ADD COLUMN subnav_label TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE categories ADD COLUMN subnav_order INTEGER NOT NULL DEFAULT 0",
                [],
            );
            for (slug, name, label, order) in [
                (
                    "macos-tips-updates-troubleshooting",
                    "macOS Tips, Updates & Troubleshooting",
                    "macOS",
                    10,
                ),
                (
                    "window-managers-mac-apps",
                    "Window Managers & Mac Apps",
                    "Mac Apps",
                    20,
                ),
                (
                    "macbook-pro-air-neo",
                    "MacBook Pro, Air & Neo",
                    "MacBooks",
                    30,
                ),
                (
                    "apple-silicon-benchmarks-rumors",
                    "Apple Silicon Benchmarks & Rumors",
                    "Apple Silicon",
                    40,
                ),
                (
                    "iphone-ios-apple-intelligence",
                    "iPhone, iOS & Apple Intelligence",
                    "iPhone & AI",
                    50,
                ),
            ] {
                conn.execute(
                    "UPDATE categories
                     SET subnav_enabled = 1, subnav_label = ?1, subnav_order = ?2
                     WHERE node_type = 'forum' AND (slug = ?3 OR name = ?4)",
                    params![label, order, slug, name],
                )?;
            }
        }
        if version == 16 && !already_applied {
            let _ = conn.execute("ALTER TABLE threads ADD COLUMN deleted_at TEXT", []);
            let _ = conn.execute(
                "ALTER TABLE threads ADD COLUMN deleted_by INTEGER REFERENCES users(id) ON DELETE SET NULL",
                [],
            );
            let _ = conn.execute("ALTER TABLE posts ADD COLUMN deleted_at TEXT", []);
            let _ = conn.execute(
                "ALTER TABLE posts ADD COLUMN deleted_by INTEGER REFERENCES users(id) ON DELETE SET NULL",
                [],
            );
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_threads_deleted ON threads(deleted_at)",
                [],
            );
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_posts_deleted ON posts(thread_id, deleted_at)",
                [],
            );
        }
        if version == 17 {
            let columns = [
                (
                    "users",
                    "email_followed_replies",
                    "ALTER TABLE users ADD COLUMN email_followed_replies INTEGER NOT NULL DEFAULT 1",
                ),
                (
                    "users",
                    "email_unsub_token",
                    "ALTER TABLE users ADD COLUMN email_unsub_token TEXT NOT NULL DEFAULT ''",
                ),
                (
                    "thread_follows",
                    "last_emailed_at",
                    "ALTER TABLE thread_follows ADD COLUMN last_emailed_at TEXT",
                ),
            ];
            let has_all_columns =
                columns
                    .iter()
                    .try_fold(true, |all_present, (table, column, _)| {
                        Ok::<_, rusqlite::Error>(all_present && column_exists(conn, table, column)?)
                    })?;

            if !already_applied || !has_all_columns {
                conn.execute_batch("SAVEPOINT migration_17")?;
                let migration_result = (|| -> Result<()> {
                    for (table, column, alter_sql) in columns {
                        if !column_exists(conn, table, column)? {
                            conn.execute(alter_sql, [])?;
                        }
                    }
                    conn.execute(
                        "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at)
                         VALUES (?1, ?2, ?3)",
                        params![version, name, now],
                    )?;
                    Ok(())
                })();

                if let Err(error) = migration_result {
                    conn.execute_batch("ROLLBACK TO migration_17; RELEASE migration_17")?;
                    return Err(error);
                }
                conn.execute_batch("RELEASE migration_17")?;
            }
            continue;
        }
        if version == 18 && !already_applied {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS forum_moderators (
                    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
                    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (user_id, category_id)
                );
                CREATE INDEX IF NOT EXISTS idx_forum_moderators_category
                    ON forum_moderators(category_id);
                CREATE INDEX IF NOT EXISTS idx_forum_moderators_user
                    ON forum_moderators(user_id);",
            )?;
        }
        if version == 19 && !already_applied {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS thread_tags (
                    thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                    tag TEXT NOT NULL COLLATE NOCASE,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (thread_id, tag)
                );
                CREATE INDEX IF NOT EXISTS idx_thread_tags_tag
                    ON thread_tags(tag);",
            )?;
            conn.execute(
                "INSERT OR IGNORE INTO thread_tags (thread_id, tag, created_at)
                 SELECT id, TRIM(prefix), created_at FROM threads
                 WHERE prefix IS NOT NULL
                   AND TRIM(prefix) <> ''
                   AND LENGTH(TRIM(prefix)) <= 32",
                [],
            )?;
        }
        if version == 20 && !already_applied {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS tag_metadata (
                    tag TEXT PRIMARY KEY COLLATE NOCASE,
                    description TEXT NOT NULL DEFAULT '',
                    color TEXT NOT NULL DEFAULT '',
                    updated_at TEXT NOT NULL,
                    updated_by INTEGER REFERENCES users(id) ON DELETE SET NULL
                );",
            )?;
        }
        if version == 21 && !already_applied {
            let _ = conn.execute(
                "ALTER TABLE tag_metadata ADD COLUMN color TEXT NOT NULL DEFAULT ''",
                [],
            );
        }
        if version == 22 && !already_applied {
            conn.execute(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_users_username_nocase ON users(username COLLATE NOCASE)",
                [],
            )?;
        }
        if version == 23 && !already_applied && !column_exists(conn, "threads", "accepted_post_id")?
        {
            conn.execute(
                "ALTER TABLE threads ADD COLUMN accepted_post_id INTEGER",
                [],
            )?;
        }
        if version == 24 && !already_applied {
            if !column_exists(conn, "threads", "pending_approval")? {
                conn.execute(
                    "ALTER TABLE threads ADD COLUMN pending_approval INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
            if !column_exists(conn, "posts", "pending_approval")? {
                conn.execute(
                    "ALTER TABLE posts ADD COLUMN pending_approval INTEGER NOT NULL DEFAULT 0",
                    [],
                )?;
            }
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_threads_pending ON threads(pending_approval) WHERE pending_approval = 1",
                [],
            )?;
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_posts_pending ON posts(pending_approval) WHERE pending_approval = 1",
                [],
            )?;
        }
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![version, name, now],
        )?;
    }
    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}
