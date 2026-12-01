use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, Result};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::i18n::{
    format_exact_date, format_joined_date, format_reaction_count, format_relative_time, UiText,
};
use crate::markdown::{plain_snippet, render_safe_markdown, slugify};
use crate::models::{
    AdminMemberRow, AuditLogEntry, BookmarkItem, Category, EditablePost, ForumStats, PostView,
    ProfilePostSummary, ReactionCount, ReportItem, SearchHit, ThreadDetail, ThreadPreview,
    ThreadSummary, UserProfile,
};
use crate::permissions::Actor;

pub type UserProfileBundle = (UserProfile, Vec<ThreadSummary>, Vec<ProfilePostSummary>);

#[derive(Debug, Clone)]
pub struct DoctorSummary {
    pub integrity: String,
    pub journal_mode: String,
    pub schema_version: i64,
    pub admin_count: i64,
    pub category_count: i64,
    pub thread_count: i64,
    pub post_count: i64,
    pub user_count: i64,
    pub open_reports: i64,
}

#[derive(Debug, Clone)]
pub struct SessionContext {
    pub user_id: i64,
    pub username: String,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_banned: bool,
    pub csrf_token: String,
}

impl SessionContext {
    pub fn actor(&self) -> Actor {
        Actor {
            user_id: Some(self.user_id),
            is_admin: self.is_admin,
            is_moderator: self.is_moderator,
            is_banned: self.is_banned,
        }
    }
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &str) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;
            ",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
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
                view_count INTEGER NOT NULL DEFAULT 1,
                reply_count INTEGER NOT NULL DEFAULT 0,
                reaction_count INTEGER NOT NULL DEFAULT 0,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_locked INTEGER NOT NULL DEFAULT 0,
                is_wiki INTEGER NOT NULL DEFAULT 0,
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
                edited_at TEXT
            );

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

            CREATE TABLE IF NOT EXISTS post_reports (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                reporter_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                reason TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'open',
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_reports_status ON post_reports(status, created_at DESC);

            INSERT OR IGNORE INTO forum_settings (key, value) VALUES
                ('forum_name', 'NeoForum'), ('forum_logo_url', ''), ('forum_language', 'en');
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
            "UPDATE users SET is_admin = 1, password_hash = (SELECT password_hash FROM forum_admins WHERE user_id = users.id) WHERE id IN (SELECT user_id FROM forum_admins WHERE user_id IS NOT NULL)",
            [],
        );
        conn.execute("CREATE UNIQUE INDEX IF NOT EXISTS idx_single_forum_admin ON users(is_admin) WHERE is_admin = 1", [])?;
        apply_versioned_migrations(&conn)?;
        Ok(())
    }

    pub fn backup_to(&self, dest: &std::path::Path) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let dest_str = dest
            .to_str()
            .ok_or_else(|| rusqlite::Error::InvalidParameterName("non-UTF8 backup path".into()))?;
        conn.execute("VACUUM INTO ?1", params![dest_str])?;
        Ok(())
    }

    pub fn doctor_summary(&self) -> Result<DoctorSummary> {
        let conn = self.conn.lock().unwrap();
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let journal_mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        let schema_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let admin_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| {
                r.get(0)
            })?;
        let category_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
        let thread_count: i64 = conn.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?;
        let post_count: i64 = conn.query_row("SELECT COUNT(*) FROM posts", [], |r| r.get(0))?;
        let user_count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let open_reports: i64 = conn.query_row(
            "SELECT COUNT(*) FROM post_reports WHERE status = 'open'",
            [],
            |r| r.get(0),
        )?;
        Ok(DoctorSummary {
            integrity,
            journal_mode,
            schema_version,
            admin_count,
            category_count,
            thread_count,
            post_count,
            user_count,
            open_reports,
        })
    }

    pub fn forum_settings(&self) -> Result<(String, String)> {
        let conn = self.conn.lock().unwrap();
        let name = conn.query_row(
            "SELECT value FROM forum_settings WHERE key = 'forum_name'",
            [],
            |r| r.get(0),
        )?;
        let logo = conn.query_row(
            "SELECT value FROM forum_settings WHERE key = 'forum_logo_url'",
            [],
            |r| r.get(0),
        )?;
        Ok((name, logo))
    }

    pub fn save_forum_settings(&self, name: &str, logo_url: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE forum_settings SET value = ?1 WHERE key = 'forum_name'",
            params![name.trim()],
        )?;
        conn.execute(
            "UPDATE forum_settings SET value = ?1 WHERE key = 'forum_logo_url'",
            params![logo_url.trim()],
        )?;
        Ok(())
    }

    pub fn forum_language(&self) -> String {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'forum_language'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "en".into())
    }

    pub fn save_forum_language(&self, language: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("INSERT INTO forum_settings (key, value) VALUES ('forum_language', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![language])?;
        Ok(())
    }

    pub fn has_admin(&self) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| {
                r.get(0)
            })?;
        Ok(count > 0)
    }

    pub fn create_first_admin(&self, username: &str, email: &str, password: &str) -> Result<bool> {
        if self.has_admin()? {
            return Ok(false);
        }
        self.insert_user(username, email, password, true)?;
        Ok(true)
    }

    pub fn register_user(&self, username: &str, email: &str, password: &str) -> Result<i64> {
        self.insert_user(username, email, password, false)
    }

    fn insert_user(
        &self,
        username: &str,
        email: &str,
        password: &str,
        is_admin: bool,
    ) -> Result<i64> {
        let password_hash = Argon2::default()
            .hash_password(password.as_bytes())
            .map_err(|_| rusqlite::Error::InvalidParameterName("password hashing failed".into()))?
            .to_string();
        let name = username.trim();
        let initials = name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let palette = [
            "#2d5a8c", "#5b4b8a", "#2c6e63", "#336644", "#8c4a2d", "#7c3f58",
        ];
        let color = palette[name.len() % palette.len()];
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO users (username, email, password_hash, is_admin, initials, avatar_color, role_label, post_count, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![name, email.trim(), password_hash, is_admin as i64, initials, color, if is_admin { "Administrator" } else { "Member" }, Utc::now().to_rfc3339()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn login_user(&self, login: &str, password: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, i64)> = conn.query_row(
            "SELECT id, password_hash, COALESCE(is_banned, 0) FROM users WHERE (username = ?1 COLLATE NOCASE OR email = ?1 COLLATE NOCASE) AND password_hash IS NOT NULL",
            params![login.trim()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (user_id, hash, is_banned) = match row {
            Ok(row) => row,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(err) => return Err(err),
        };
        if is_banned == 1 {
            return Ok(None);
        }
        let parsed = match PasswordHash::new(&hash) {
            Ok(hash) => hash,
            Err(_) => return Ok(None),
        };
        if Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_err()
        {
            return Ok(None);
        }
        let now = Utc::now();
        let _ = conn.execute(
            "DELETE FROM user_sessions WHERE expires_at <= ?1",
            params![now.to_rfc3339()],
        );
        let token = crate::security::generate_token();
        let csrf = crate::security::generate_token();
        let expires = (now + Duration::days(14)).to_rfc3339();
        conn.execute("INSERT INTO user_sessions (token, user_id, csrf_token, expires_at) VALUES (?1, ?2, ?3, ?4)", params![token, user_id, csrf, expires])?;
        Ok(Some(token))
    }

    pub fn session_context(&self, token: &str) -> Result<Option<SessionContext>> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT u.id, u.username, u.is_admin, COALESCE(u.is_moderator, 0), COALESCE(u.is_banned, 0), s.csrf_token
             FROM user_sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token = ?1 AND s.expires_at > ?2 AND COALESCE(u.is_banned, 0) = 0",
            params![token, Utc::now().to_rfc3339()],
            |r| {
                Ok(SessionContext {
                    user_id: r.get(0)?,
                    username: r.get(1)?,
                    is_admin: r.get::<_, i64>(2)? == 1,
                    is_moderator: r.get::<_, i64>(3)? == 1,
                    is_banned: r.get::<_, i64>(4)? == 1,
                    csrf_token: r.get(5)?,
                })
            },
        );
        match result {
            Ok(context) => Ok(Some(context)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn validate_csrf(&self, token: &str, submitted: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let stored: rusqlite::Result<String> = conn.query_row(
            "SELECT csrf_token FROM user_sessions WHERE token = ?1 AND expires_at > ?2",
            params![token, Utc::now().to_rfc3339()],
            |r| r.get(0),
        );
        Ok(stored
            .map(|value| crate::security::constant_time_eq(value.as_bytes(), submitted.as_bytes()))
            .unwrap_or(false))
    }

    pub fn logout_user(&self, token: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM user_sessions WHERE token = ?1", params![token])?;
        Ok(())
    }

    pub fn create_category(&self, name: &str, description: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let order: i64 = conn.query_row(
            "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM categories",
            [],
            |r| r.get(0),
        )?;
        let slug = slugify(name);
        conn.execute(
            "INSERT INTO categories (name, slug, description, icon, accent_color, sort_order) VALUES (?1, ?2, ?3, 'forum', '#5273a3', ?4)",
            params![name.trim(), slug, description.trim(), order],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn get_stats(&self) -> Result<ForumStats> {
        let conn = self.conn.lock().unwrap();
        let total_threads: i64 =
            conn.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?;
        let total_posts: i64 = conn.query_row("SELECT COUNT(*) FROM posts", [], |r| r.get(0))?;
        let total_users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let unanswered_threads: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE reply_count = 0",
            [],
            |r| r.get(0),
        )?;
        Ok(ForumStats {
            total_threads,
            total_posts,
            total_users,
            unanswered_threads,
        })
    }

    pub fn list_categories(&self) -> Result<Vec<Category>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "
            SELECT
                c.id, c.name, c.slug, c.description, c.icon, c.accent_color,
                (SELECT COUNT(*) FROM threads t WHERE t.category_id = c.id) AS thread_count,
                (SELECT COUNT(*) FROM posts p JOIN threads t ON p.thread_id = t.id WHERE t.category_id = c.id) AS post_count,
                (SELECT t.title FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_title,
                (SELECT t.slug || '.' || t.id FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_slug,
                (SELECT t.last_post_at FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_at,
                (SELECT u.username FROM threads t JOIN users u ON u.id = t.last_poster_id WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_user
            FROM categories c
            ORDER BY c.sort_order ASC, c.id ASC
            ",
        )?;

        let rows = stmt.query_map([], |row| {
            let latest_slug: Option<String> = row.get(9)?;
            let latest_at: Option<String> = row.get(10)?;
            Ok(Category {
                id: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                description: row.get(3)?,
                icon: row.get(4)?,
                accent_color: row.get(5)?,
                thread_count: row.get(6)?,
                post_count: row.get(7)?,
                latest_thread_title: row.get(8)?,
                latest_thread_url: latest_slug.map(|s| format!("/threads/{}/", s)),
                latest_post_ago: latest_at.map(|ts| format_relative_time(&ts, &language)),
                latest_poster_name: row.get(11)?,
            })
        })?;

        rows.collect()
    }

    pub fn get_category_by_slug(&self, slug: &str) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.slug == slug))
    }

    pub fn get_category_by_id(&self, id: i64) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.id == id))
    }

    pub fn get_thread_canonical(&self, thread_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let res = conn.query_row(
            "SELECT id, slug FROM threads WHERE id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match res {
            Ok(pair) => Ok(Some(pair)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn fetch_all_thread_summaries(
        &self,
        category_slug: Option<&str>,
    ) -> Result<Vec<ThreadSummary>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let sql = "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, c.icon, c.accent_color,
                u.username, u.initials, u.avatar_color,
                lp.username, lp.initials, lp.avatar_color,
                t.reply_count, t.view_count, t.reaction_count,
                t.created_at, t.last_post_at, t.is_pinned, t.is_locked, t.is_wiki
            FROM threads t
            JOIN categories c ON t.category_id = c.id
            JOIN users u ON t.author_id = u.id
            JOIN users lp ON t.last_poster_id = lp.id
            WHERE (?1 IS NULL OR c.slug = ?1)
            ORDER BY t.is_pinned DESC, t.last_post_at DESC
        ";
        let mut stmt = conn.prepare(sql)?;
        let now = Utc::now();

        let rows = stmt.query_map(params![category_slug], |row| {
            let created_raw: String = row.get(19)?;
            let last_raw: String = row.get(20)?;
            let reply_count: i64 = row.get(16)?;
            let view_count: i64 = row.get(17)?;
            let reaction_count: i64 = row.get(18)?;
            let is_pinned = row.get::<_, i64>(21)? == 1;
            let is_locked = row.get::<_, i64>(22)? == 1;
            let is_wiki = row.get::<_, i64>(23)? == 1;

            let age_hours = parse_age_hours(&created_raw, now);
            let score =
                (reply_count as f64 * 2.5 + reaction_count as f64 * 1.8 + view_count as f64 * 0.04)
                    / (age_hours + 2.0).powf(1.45);

            Ok(ThreadSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                slug: row.get(2)?,
                prefix: row.get(3)?,
                prefix_color: row.get(4)?,
                category_id: row.get(5)?,
                category_name: row.get(6)?,
                category_slug: row.get(7)?,
                category_icon: row.get(8)?,
                category_color: row.get(9)?,
                author_name: row.get(10)?,
                author_initials: row.get(11)?,
                author_color: row.get(12)?,
                last_poster_name: row.get(13)?,
                last_poster_initials: row.get(14)?,
                last_poster_color: row.get(15)?,
                reply_count,
                view_count,
                reaction_count,
                created_ago: format_relative_time(&created_raw, &language),
                last_post_ago: format_relative_time(&last_raw, &language),
                is_pinned,
                is_locked,
                is_wiki,
                needs_reply_slot: false,
                trending_rank: None,
                trending_score: score,
            })
        })?;

        rows.collect()
    }

    pub fn list_trending(&self, category_slug: Option<&str>) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(category_slug)?;

        let mut pinned = Vec::new();
        let mut active = Vec::new();
        let mut unanswered = Vec::new();

        for t in all {
            if t.is_pinned {
                pinned.push(t);
            } else if t.reply_count == 0 {
                unanswered.push(t);
            } else {
                active.push(t);
            }
        }

        active.sort_by(|a, b| {
            b.trending_score
                .partial_cmp(&a.trending_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        for (i, t) in active.iter_mut().enumerate() {
            t.trending_rank = Some(i + 1);
        }

        let mut feed = Vec::new();
        feed.extend(pinned);

        let mut u_iter = unanswered.into_iter();
        let mut inserted_active = 0usize;

        for t in active {
            feed.push(t);
            inserted_active += 1;
            if inserted_active == 3 || inserted_active == 7 {
                if let Some(mut u) = u_iter.next() {
                    u.needs_reply_slot = true;
                    feed.push(u);
                }
            }
        }
        for mut u in u_iter {
            u.needs_reply_slot = true;
            feed.push(u);
        }

        Ok(feed)
    }

    pub fn list_new_posts(&self) -> Result<Vec<ThreadSummary>> {
        self.fetch_all_thread_summaries(None)
    }

    pub fn list_unanswered(&self) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(None)?;
        Ok(all
            .into_iter()
            .filter(|t| t.reply_count == 0)
            .map(|mut t| {
                t.needs_reply_slot = true;
                t
            })
            .collect())
    }

    pub fn list_wikiposts(&self) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(None)?;
        Ok(all.into_iter().filter(|t| t.is_wiki).collect())
    }

    pub fn get_thread_and_posts(
        &self,
        thread_id: i64,
        sort_by_reactions: bool,
    ) -> Result<Option<(ThreadDetail, Vec<PostView>)>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let _ = conn.execute(
            "UPDATE threads SET view_count = view_count + 1 WHERE id = ?1",
            params![thread_id],
        );

        let mut t_stmt = conn.prepare(
            "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, u.username, t.author_id,
                t.view_count, t.reply_count, t.is_pinned, t.is_locked, t.is_wiki, t.created_at
            FROM threads t
            JOIN categories c ON t.category_id = c.id
            JOIN users u ON t.author_id = u.id
            WHERE t.id = ?1
            ",
        )?;

        let mut rows = t_stmt.query(params![thread_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };

        let op_user_id: i64 = row.get(9)?;
        let created_raw: String = row.get(15)?;
        let mut thread = ThreadDetail {
            id: row.get(0)?,
            title: row.get(1)?,
            slug: row.get(2)?,
            prefix: row.get(3)?,
            prefix_color: row.get(4)?,
            category_id: row.get(5)?,
            category_name: row.get(6)?,
            category_slug: row.get(7)?,
            author_name: row.get(8)?,
            view_count: row.get(10)?,
            reply_count: row.get(11)?,
            is_pinned: row.get::<_, i64>(12)? == 1,
            is_locked: row.get::<_, i64>(13)? == 1,
            is_wiki: row.get::<_, i64>(14)? == 1,
            created_display: format_relative_time(&created_raw, &language),
            last_post_id: 0,
        };
        drop(rows);
        drop(t_stmt);

        let mut p_stmt = conn.prepare(
            "
            SELECT
                p.id, p.thread_id, p.post_number, p.author_id,
                u.username, u.initials, u.avatar_color, u.role_label, u.signature, u.created_at, u.post_count,
                p.body_md, p.body_html, p.created_at, p.edited_at
            FROM posts p
            JOIN users u ON p.author_id = u.id
            WHERE p.thread_id = ?1
            ORDER BY p.post_number ASC
            ",
        )?;

        struct RawPostRow {
            id: i64,
            thread_id: i64,
            post_number: i64,
            author_id: i64,
            username: String,
            initials: String,
            avatar_color: String,
            role_label: String,
            signature: Option<String>,
            joined_at: String,
            post_count: i64,
            body_md: String,
            body_html: String,
            created_at: String,
            edited_at: Option<String>,
        }

        let raw_posts: Vec<RawPostRow> = p_stmt
            .query_map(params![thread_id], |r| {
                Ok(RawPostRow {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    post_number: r.get(2)?,
                    author_id: r.get(3)?,
                    username: r.get(4)?,
                    initials: r.get(5)?,
                    avatar_color: r.get(6)?,
                    role_label: r.get(7)?,
                    signature: r.get(8)?,
                    joined_at: r.get(9)?,
                    post_count: r.get(10)?,
                    body_md: r.get(11)?,
                    body_html: r.get(12)?,
                    created_at: r.get(13)?,
                    edited_at: r.get(14)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        let mut posts = Vec::with_capacity(raw_posts.len());
        for RawPostRow {
            id: pid,
            thread_id: tid,
            post_number: pnum,
            author_id: uid,
            username: uname,
            initials: init,
            avatar_color: color,
            role_label: role,
            signature: sig,
            joined_at: u_joined,
            post_count: uposts,
            body_md,
            body_html,
            created_at,
            edited_at,
        } in raw_posts
        {
            let reactions = load_post_reactions(&conn, pid)?;
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let is_recent = parse_age_hours(&created_at, Utc::now()) <= 3.0;
            thread.last_post_id = pid;
            posts.push(PostView {
                id: pid,
                thread_id: tid,
                post_number: pnum,
                author_id: uid,
                author_name: uname,
                author_initials: init,
                author_color: color,
                author_role: role,
                author_signature: sig,
                author_joined: format_joined_date(&u_joined, &language),
                author_posts: uposts,
                is_op: uid == op_user_id,
                body_html,
                quote_text: plain_snippet(&body_md, 180),
                created_ago: format_relative_time(&created_at, &language),
                created_exact: format_exact_date(&created_at, &language),
                edited_ago: edited_at
                    .as_deref()
                    .map(|ts| format_relative_time(ts, &language)),
                is_recent,
                is_bookmarked: false,
                can_edit: false,
                total_reactions,
                reaction_summary: format_reaction_count(total_reactions, &language),
                reactions,
            });
        }

        if sort_by_reactions && posts.len() > 1 {
            // Keep OP (#1) first, sort remaining replies by total reaction score descending
            let op = posts.remove(0);
            posts.sort_by(|a, b| {
                b.total_reactions
                    .cmp(&a.total_reactions)
                    .then_with(|| a.post_number.cmp(&b.post_number))
            });
            posts.insert(0, op);
        }

        Ok(Some((thread, posts)))
    }

    pub fn get_thread_preview(&self, thread_id: i64) -> Result<Option<ThreadPreview>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT t.id, t.title, u.username, c.name, p.body_md, t.reply_count, t.view_count
            FROM threads t
            JOIN users u ON t.author_id = u.id
            JOIN categories c ON t.category_id = c.id
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
            WHERE t.id = ?1
            ",
        )?;
        let mut rows = stmt.query(params![thread_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let md: String = row.get(4)?;
        Ok(Some(ThreadPreview {
            id: row.get(0)?,
            title: row.get(1)?,
            author_name: row.get(2)?,
            category_name: row.get(3)?,
            snippet: plain_snippet(&md, 220),
            reply_count: row.get(5)?,
            view_count: row.get(6)?,
        }))
    }

    pub fn react_to_post(&self, post_id: i64, kind: &str) -> Result<Vec<ReactionCount>> {
        let allowed = match kind {
            "like" | "love" | "insight" => kind,
            _ => "like",
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO post_reactions (post_id, kind, count) VALUES (?1, ?2, 1)
             ON CONFLICT(post_id, kind) DO UPDATE SET count = count + 1",
            params![post_id, allowed],
        )?;
        let thread_id: i64 = conn.query_row(
            "SELECT thread_id FROM posts WHERE id = ?1",
            params![post_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE threads SET reaction_count = reaction_count + 1 WHERE id = ?1",
            params![thread_id],
        )?;
        load_post_reactions(&conn, post_id)
    }

    pub fn add_reply(&self, thread_id: i64, user_id: i64, body_md: &str) -> Result<PostView> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let op_user_id: i64 = conn.query_row(
            "SELECT author_id FROM threads WHERE id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        let next_num: i64 = conn.query_row(
            "SELECT COALESCE(MAX(post_number), 0) + 1 FROM posts WHERE thread_id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        let now = Utc::now().to_rfc3339();
        let body_html = render_safe_markdown(body_md);

        conn.execute(
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![thread_id, user_id, next_num, body_md, body_html, now],
        )?;
        let post_id = conn.last_insert_rowid();

        conn.execute(
            "UPDATE threads
             SET reply_count = reply_count + 1, last_post_at = ?1, last_poster_id = ?2
             WHERE id = ?3",
            params![now, user_id, thread_id],
        )?;
        conn.execute(
            "UPDATE users SET post_count = post_count + 1 WHERE id = ?1",
            params![user_id],
        )?;

        let title: String = conn.query_row(
            "SELECT title FROM threads WHERE id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
            params![thread_id, title, body_md],
        )?;

        let (uname, init, color, role, sig, u_joined, uposts): (
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            i64,
        ) = conn.query_row(
            "SELECT username, initials, avatar_color, role_label, signature, created_at, post_count FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )?;

        let reactions = load_post_reactions(&conn, post_id)?;
        Ok(PostView {
            id: post_id,
            thread_id,
            post_number: next_num,
            author_id: user_id,
            author_name: uname,
            author_initials: init,
            author_color: color,
            author_role: role,
            author_signature: sig,
            author_joined: format_joined_date(&u_joined, &language),
            author_posts: uposts,
            is_op: user_id == op_user_id,
            body_html,
            quote_text: plain_snippet(body_md, 180),
            created_ago: format_relative_time(&now, &language),
            created_exact: format_exact_date(&now, &language),
            edited_ago: None,
            is_recent: true,
            is_bookmarked: false,
            can_edit: true,
            total_reactions: 0,
            reaction_summary: String::new(),
            reactions,
        })
    }

    pub fn create_thread(
        &self,
        category_id: i64,
        author_id: i64,
        title: &str,
        prefix: Option<&str>,
        body_md: &str,
        is_wiki: bool,
    ) -> Result<(i64, String)> {
        let conn = self.conn.lock().unwrap();
        let slug = slugify(title);
        let now = Utc::now().to_rfc3339();
        let clean_prefix = prefix.map(|s| s.trim()).filter(|s| !s.is_empty());
        let prefix_color = "#1d5fa7";

        conn.execute(
            "INSERT INTO threads (
                category_id, author_id, title, slug, prefix, prefix_color,
                view_count, reply_count, reaction_count, is_pinned, is_wiki,
                created_at, last_post_at, last_poster_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?2)",
            params![
                category_id,
                author_id,
                title.trim(),
                slug,
                clean_prefix,
                prefix_color,
                if is_wiki { 1 } else { 0 },
                now
            ],
        )?;
        let thread_id = conn.last_insert_rowid();
        let body_html = render_safe_markdown(body_md);

        conn.execute(
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5)",
            params![thread_id, author_id, body_md, body_html, now],
        )?;
        conn.execute(
            "UPDATE users SET post_count = post_count + 1 WHERE id = ?1",
            params![author_id],
        )?;
        conn.execute(
            "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
            params![thread_id, title.trim(), body_md],
        )?;

        Ok((thread_id, slug))
    }

    pub fn search_fts(&self, query: &str) -> Result<Vec<SearchHit>> {
        let cleaned: Vec<String> = query
            .split_whitespace()
            .map(|tok| {
                tok.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty())
            .map(|s| format!("{}*", s))
            .collect();

        if cleaned.is_empty() {
            return Ok(Vec::new());
        }
        let fts_query = cleaned.join(" ");
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT DISTINCT t.id, t.title, t.slug, c.name, p.body_md, t.reply_count
            FROM threads_fts f
            JOIN threads t ON t.id = f.thread_id
            JOIN categories c ON c.id = t.category_id
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
            WHERE threads_fts MATCH ?1
            ORDER BY bm25(threads_fts)
            LIMIT 8
            ",
        )?;

        let rows = stmt.query_map(params![fts_query], |r| {
            let md: String = r.get(4)?;
            Ok(SearchHit {
                thread_id: r.get(0)?,
                title: r.get(1)?,
                slug: r.get(2)?,
                category_name: r.get(3)?,
                snippet: plain_snippet(&md, 115),
                reply_count: r.get(5)?,
            })
        })?;

        rows.collect()
    }

    pub fn is_thread_locked(&self, thread_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let res: rusqlite::Result<i64> = conn.query_row(
            "SELECT is_locked FROM threads WHERE id = ?1",
            params![thread_id],
            |r| r.get(0),
        );
        match res {
            Ok(v) => Ok(Some(v == 1)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn toggle_thread_pin(
        &self,
        thread_id: i64,
        actor_id: i64,
    ) -> Result<Option<(String, bool)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, String, i64)> = conn.query_row(
            "SELECT slug, title, is_pinned FROM threads WHERE id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (slug, title, current) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let next = if current == 1 { 0 } else { 1 };
        conn.execute(
            "UPDATE threads SET is_pinned = ?1 WHERE id = ?2",
            params![next, thread_id],
        )?;
        let action = if next == 1 {
            "pin_thread"
        } else {
            "unpin_thread"
        };
        record_audit_log(&conn, actor_id, action, "thread", thread_id, &title)?;
        Ok(Some((slug, next == 1)))
    }

    pub fn toggle_thread_lock(
        &self,
        thread_id: i64,
        actor_id: i64,
    ) -> Result<Option<(String, bool)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, String, i64)> = conn.query_row(
            "SELECT slug, title, is_locked FROM threads WHERE id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (slug, title, current) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let next = if current == 1 { 0 } else { 1 };
        conn.execute(
            "UPDATE threads SET is_locked = ?1 WHERE id = ?2",
            params![next, thread_id],
        )?;
        let action = if next == 1 {
            "lock_thread"
        } else {
            "unlock_thread"
        };
        record_audit_log(&conn, actor_id, action, "thread", thread_id, &title)?;
        Ok(Some((slug, next == 1)))
    }

    pub fn delete_thread(&self, thread_id: i64, actor_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, String)> = conn.query_row(
            "SELECT c.id, c.slug, t.title FROM threads t JOIN categories c ON c.id = t.category_id WHERE t.id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (cat_id, cat_slug, title) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };

        let mut counts_stmt = conn.prepare(
            "SELECT author_id, COUNT(*) FROM posts WHERE thread_id = ?1 GROUP BY author_id",
        )?;
        let author_counts: Vec<(i64, i64)> = counts_stmt
            .query_map(params![thread_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>>>()?;
        drop(counts_stmt);

        for (uid, cnt) in author_counts {
            conn.execute(
                "UPDATE users SET post_count = MAX(0, post_count - ?1) WHERE id = ?2",
                params![cnt, uid],
            )?;
        }
        conn.execute(
            "DELETE FROM threads_fts WHERE thread_id = ?1",
            params![thread_id],
        )?;
        conn.execute("DELETE FROM threads WHERE id = ?1", params![thread_id])?;
        record_audit_log(
            &conn,
            actor_id,
            "delete_thread",
            "thread",
            thread_id,
            &title,
        )?;
        Ok(Some((cat_id, cat_slug)))
    }

    pub fn delete_post(&self, post_id: i64, actor_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, i64, i64)> = conn.query_row(
            "SELECT p.thread_id, t.slug, p.author_id, p.post_number
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1",
            params![post_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        );
        let (thread_id, slug, author_id, post_number) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        if post_number <= 1 {
            return Ok(None);
        }

        conn.execute("DELETE FROM posts WHERE id = ?1", params![post_id])?;
        conn.execute(
            "UPDATE users SET post_count = MAX(0, post_count - 1) WHERE id = ?1",
            params![author_id],
        )?;
        let (last_at, last_poster): (String, i64) = conn.query_row(
            "SELECT created_at, author_id FROM posts WHERE thread_id = ?1 ORDER BY post_number DESC LIMIT 1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let reply_count: i64 = conn.query_row(
            "SELECT MAX(0, COUNT(*) - 1) FROM posts WHERE thread_id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE threads SET reply_count = ?1, last_post_at = ?2, last_poster_id = ?3 WHERE id = ?4",
            params![reply_count, last_at, last_poster, thread_id],
        )?;
        record_audit_log(
            &conn,
            actor_id,
            "delete_post",
            "post",
            post_id,
            &format!("thread #{thread_id} post #{post_number}"),
        )?;
        Ok(Some((thread_id, slug)))
    }

    pub fn get_post_location(
        &self,
        post_id: i64,
        per_page: usize,
    ) -> Result<Option<(i64, String, usize)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, i64)> = conn.query_row(
            "SELECT p.thread_id, t.slug, p.post_number
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1",
            params![post_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (thread_id, slug, post_number) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let rank: usize = conn.query_row(
            "SELECT COUNT(*) FROM posts WHERE thread_id = ?1 AND post_number <= ?2",
            params![thread_id, post_number],
            |r| r.get::<_, i64>(0).map(|v| v.max(1) as usize),
        )?;
        let page = ((rank - 1) / per_page.max(1)) + 1;
        Ok(Some((thread_id, slug, page)))
    }

    pub fn list_recent_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogEntry>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT m.id, u.username, m.action, m.target_type, m.target_id, m.details, m.created_at
             FROM moderation_logs m
             JOIN users u ON u.id = m.actor_id
             ORDER BY m.id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let created_raw: String = r.get(6)?;
            Ok(AuditLogEntry {
                id: r.get(0)?,
                actor_name: r.get(1)?,
                action: r.get(2)?,
                target_type: r.get(3)?,
                target_id: r.get(4)?,
                details: r.get(5)?,
                created_ago: format_relative_time(&created_raw, &language),
            })
        })?;
        rows.collect()
    }

    pub fn get_user_profile(&self, username: &str) -> Result<Option<UserProfileBundle>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        struct RawProfileRow {
            id: i64,
            uname: String,
            initials: String,
            avatar_color: String,
            role_label: String,
            is_admin: bool,
            is_moderator: bool,
            is_banned: bool,
            signature: Option<String>,
            joined_raw: String,
            post_count: i64,
        }
        let row: rusqlite::Result<RawProfileRow> = conn.query_row(
            "SELECT id, username, initials, avatar_color, role_label, is_admin, COALESCE(is_moderator, 0), COALESCE(is_banned, 0), signature, created_at, post_count
             FROM users WHERE username = ?1 COLLATE NOCASE",
            params![username.trim()],
            |r| {
                Ok(RawProfileRow {
                    id: r.get(0)?,
                    uname: r.get(1)?,
                    initials: r.get(2)?,
                    avatar_color: r.get(3)?,
                    role_label: r.get(4)?,
                    is_admin: r.get::<_, i64>(5)? == 1,
                    is_moderator: r.get::<_, i64>(6)? == 1,
                    is_banned: r.get::<_, i64>(7)? == 1,
                    signature: r.get(8)?,
                    joined_raw: r.get(9)?,
                    post_count: r.get(10)?,
                })
            },
        );
        let RawProfileRow {
            id,
            uname,
            initials,
            avatar_color,
            role_label,
            is_admin,
            is_moderator,
            is_banned,
            signature,
            joined_raw,
            post_count,
        } = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };

        let thread_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE author_id = ?1",
            params![id],
            |r| r.get(0),
        )?;

        let mut t_stmt = conn.prepare(
            "SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, c.icon, c.accent_color,
                u.username, u.initials, u.avatar_color,
                lp.username, lp.initials, lp.avatar_color,
                t.reply_count, t.view_count, t.reaction_count,
                t.created_at, t.last_post_at, t.is_pinned, t.is_locked, t.is_wiki
             FROM threads t
             JOIN categories c ON t.category_id = c.id
             JOIN users u ON t.author_id = u.id
             JOIN users lp ON t.last_poster_id = lp.id
             WHERE t.author_id = ?1
             ORDER BY t.created_at DESC
             LIMIT 15",
        )?;
        let threads: Vec<ThreadSummary> = t_stmt
            .query_map(params![id], |r| {
                let created_raw: String = r.get(19)?;
                let last_raw: String = r.get(20)?;
                Ok(ThreadSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    slug: r.get(2)?,
                    prefix: r.get(3)?,
                    prefix_color: r.get(4)?,
                    category_id: r.get(5)?,
                    category_name: r.get(6)?,
                    category_slug: r.get(7)?,
                    category_icon: r.get(8)?,
                    category_color: r.get(9)?,
                    author_name: r.get(10)?,
                    author_initials: r.get(11)?,
                    author_color: r.get(12)?,
                    last_poster_name: r.get(13)?,
                    last_poster_initials: r.get(14)?,
                    last_poster_color: r.get(15)?,
                    reply_count: r.get(16)?,
                    view_count: r.get(17)?,
                    reaction_count: r.get(18)?,
                    created_ago: format_relative_time(&created_raw, &language),
                    last_post_ago: format_relative_time(&last_raw, &language),
                    is_pinned: r.get::<_, i64>(21)? == 1,
                    is_locked: r.get::<_, i64>(22)? == 1,
                    is_wiki: r.get::<_, i64>(23)? == 1,
                    needs_reply_slot: false,
                    trending_rank: None,
                    trending_score: 0.0,
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        let mut p_stmt = conn.prepare(
            "SELECT p.id, p.thread_id, t.title, t.slug, p.post_number, p.body_md, p.created_at
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.author_id = ?1
             ORDER BY p.created_at DESC
             LIMIT 15",
        )?;
        let recent_posts: Vec<ProfilePostSummary> = p_stmt
            .query_map(params![id], |r| {
                let md: String = r.get(5)?;
                let created_raw: String = r.get(6)?;
                Ok(ProfilePostSummary {
                    post_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    thread_title: r.get(2)?,
                    thread_slug: r.get(3)?,
                    post_number: r.get(4)?,
                    snippet: plain_snippet(&md, 140),
                    created_ago: format_relative_time(&created_raw, &language),
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        Ok(Some((
            UserProfile {
                id,
                username: uname,
                initials,
                avatar_color,
                role_label,
                is_admin,
                is_moderator,
                is_banned,
                signature,
                joined_display: format_joined_date(&joined_raw, &language),
                post_count,
                thread_count,
            },
            threads,
            recent_posts,
        )))
    }

    pub fn update_user_signature(&self, user_id: i64, signature: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let trimmed = signature.trim();
        let val: Option<&str> = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
        conn.execute(
            "UPDATE users SET signature = ?1 WHERE id = ?2",
            params![val, user_id],
        )?;
        Ok(())
    }

    pub fn toggle_bookmark(&self, user_id: i64, post_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts WHERE id = ?1",
            params![post_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Ok(None);
        }
        let removed = conn.execute(
            "DELETE FROM post_bookmarks WHERE user_id = ?1 AND post_id = ?2",
            params![user_id, post_id],
        )?;
        if removed > 0 {
            return Ok(Some(false));
        }
        conn.execute(
            "INSERT INTO post_bookmarks (user_id, post_id, created_at) VALUES (?1, ?2, ?3)",
            params![user_id, post_id, Utc::now().to_rfc3339()],
        )?;
        Ok(Some(true))
    }

    pub fn list_user_bookmarked_post_ids(
        &self,
        user_id: i64,
        thread_id: i64,
    ) -> Result<HashSet<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT b.post_id
             FROM post_bookmarks b
             JOIN posts p ON p.id = b.post_id
             WHERE b.user_id = ?1 AND p.thread_id = ?2",
        )?;
        let ids: Vec<i64> = stmt
            .query_map(params![user_id, thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        Ok(ids.into_iter().collect())
    }

    pub fn list_user_bookmarks(&self, user_id: i64) -> Result<Vec<BookmarkItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT b.post_id, p.thread_id, t.title, u.username, p.body_md, b.created_at
             FROM post_bookmarks b
             JOIN posts p ON p.id = b.post_id
             JOIN threads t ON t.id = p.thread_id
             JOIN users u ON u.id = p.author_id
             WHERE b.user_id = ?1
             ORDER BY b.created_at DESC
             LIMIT 100",
        )?;
        let rows = stmt.query_map(params![user_id], |r| {
            let md: String = r.get(4)?;
            let saved_raw: String = r.get(5)?;
            Ok(BookmarkItem {
                post_id: r.get(0)?,
                thread_id: r.get(1)?,
                thread_title: r.get(2)?,
                author_name: r.get(3)?,
                snippet: plain_snippet(&md, 140),
                saved_ago: format_relative_time(&saved_raw, &language),
            })
        })?;
        rows.collect()
    }

    pub fn create_post_report(&self, post_id: i64, reporter_id: i64, reason: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts WHERE id = ?1",
            params![post_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Ok(false);
        }
        let already_open: i64 = conn.query_row(
            "SELECT COUNT(*) FROM post_reports WHERE post_id = ?1 AND reporter_id = ?2 AND status = 'open'",
            params![post_id, reporter_id],
            |r| r.get(0),
        )?;
        if already_open == 0 {
            conn.execute(
                "INSERT INTO post_reports (post_id, reporter_id, reason, status, created_at)
                 VALUES (?1, ?2, ?3, 'open', ?4)",
                params![post_id, reporter_id, reason.trim(), Utc::now().to_rfc3339()],
            )?;
        }
        Ok(true)
    }

    pub fn list_open_reports(&self, limit: usize) -> Result<Vec<ReportItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT r.id, r.post_id, t.title, pa.username, rep.username, p.body_md, r.created_at
             FROM post_reports r
             JOIN posts p ON p.id = r.post_id
             JOIN threads t ON t.id = p.thread_id
             JOIN users pa ON pa.id = p.author_id
             JOIN users rep ON rep.id = r.reporter_id
             WHERE r.status = 'open'
             ORDER BY r.id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let md: String = r.get(5)?;
            let created_raw: String = r.get(6)?;
            Ok(ReportItem {
                id: r.get(0)?,
                post_id: r.get(1)?,
                thread_title: r.get(2)?,
                post_author: r.get(3)?,
                reporter_name: r.get(4)?,
                snippet: plain_snippet(&md, 120),
                created_ago: format_relative_time(&created_raw, &language),
            })
        })?;
        rows.collect()
    }

    pub fn resolve_report(&self, report_id: i64, actor_id: i64, resolution: &str) -> Result<bool> {
        let status = match resolution {
            "dismissed" => "dismissed",
            _ => "resolved",
        };
        let conn = self.conn.lock().unwrap();
        let post_id: rusqlite::Result<i64> = conn.query_row(
            "SELECT post_id FROM post_reports WHERE id = ?1 AND status = 'open'",
            params![report_id],
            |r| r.get(0),
        );
        let post_id = match post_id {
            Ok(id) => id,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(false),
            Err(e) => return Err(e),
        };
        conn.execute(
            "UPDATE post_reports SET status = ?1 WHERE id = ?2",
            params![status, report_id],
        )?;
        let action = if status == "dismissed" {
            "dismiss_report"
        } else {
            "resolve_report"
        };
        record_audit_log(
            &conn,
            actor_id,
            action,
            "report",
            report_id,
            &format!("post #{post_id}"),
        )?;
        Ok(true)
    }

    pub fn get_post_for_edit(&self, post_id: i64) -> Result<Option<EditablePost>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<EditablePost> = conn.query_row(
            "SELECT p.id, p.thread_id, t.title, t.slug, t.is_locked, p.author_id, p.body_md
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1",
            params![post_id],
            |r| {
                Ok(EditablePost {
                    post_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    thread_title: r.get(2)?,
                    thread_slug: r.get(3)?,
                    thread_locked: r.get::<_, i64>(4)? == 1,
                    author_id: r.get(5)?,
                    body_md: r.get(6)?,
                })
            },
        );
        match row {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn update_post_body(
        &self,
        post_id: i64,
        actor_id: i64,
        new_body_md: &str,
        is_mod_edit: bool,
    ) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, String)> = conn.query_row(
            "SELECT p.thread_id, t.slug, t.title
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1",
            params![post_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (thread_id, slug, title) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let body_html = render_safe_markdown(new_body_md);
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE posts SET body_md = ?1, body_html = ?2, edited_at = ?3 WHERE id = ?4",
            params![new_body_md, body_html, now, post_id],
        )?;
        // Refresh FTS rows for this thread so search reflects the edited text
        conn.execute(
            "DELETE FROM threads_fts WHERE thread_id = ?1",
            params![thread_id],
        )?;
        let mut p_stmt = conn.prepare("SELECT body_md FROM posts WHERE thread_id = ?1")?;
        let bodies: Vec<String> = p_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(p_stmt);
        for b in bodies {
            conn.execute(
                "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
                params![thread_id, title, b],
            )?;
        }
        if is_mod_edit {
            record_audit_log(
                &conn,
                actor_id,
                "edit_post",
                "post",
                post_id,
                &format!("thread #{thread_id}"),
            )?;
        }
        Ok(Some((thread_id, slug)))
    }

    pub fn set_user_moderator(
        &self,
        target_user_id: i64,
        actor_id: i64,
        make_mod: bool,
    ) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, i64)> = conn.query_row(
            "SELECT username, is_admin FROM users WHERE id = ?1",
            params![target_user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        let (username, is_admin) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        if is_admin == 1 {
            return Ok(None);
        }
        let role_label = if make_mod { "Moderator" } else { "Member" };
        conn.execute(
            "UPDATE users SET is_moderator = ?1, role_label = ?2 WHERE id = ?3",
            params![if make_mod { 1 } else { 0 }, role_label, target_user_id],
        )?;
        // Rotate/revoke existing sessions after privilege change
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![target_user_id],
        )?;
        let action = if make_mod {
            "grant_moderator"
        } else {
            "revoke_moderator"
        };
        record_audit_log(&conn, actor_id, action, "user", target_user_id, &username)?;
        Ok(Some(username))
    }

    pub fn set_user_banned(
        &self,
        target_user_id: i64,
        actor_id: i64,
        actor_is_admin: bool,
        ban: bool,
    ) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, i64, i64)> = conn.query_row(
            "SELECT username, is_admin, COALESCE(is_moderator, 0) FROM users WHERE id = ?1",
            params![target_user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (username, target_is_admin, target_is_mod) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        if target_is_admin == 1 || (target_is_mod == 1 && !actor_is_admin) {
            return Ok(None);
        }
        conn.execute(
            "UPDATE users SET is_banned = ?1 WHERE id = ?2",
            params![if ban { 1 } else { 0 }, target_user_id],
        )?;
        if ban {
            conn.execute(
                "DELETE FROM user_sessions WHERE user_id = ?1",
                params![target_user_id],
            )?;
        }
        let action = if ban { "ban_user" } else { "unban_user" };
        record_audit_log(&conn, actor_id, action, "user", target_user_id, &username)?;
        Ok(Some(username))
    }

    pub fn list_members_for_admin(&self, limit: usize) -> Result<Vec<AdminMemberRow>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT id, username, role_label, is_admin, COALESCE(is_moderator, 0), COALESCE(is_banned, 0), post_count, created_at
             FROM users
             ORDER BY is_admin DESC, is_moderator DESC, id ASC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let joined_raw: String = r.get(7)?;
            Ok(AdminMemberRow {
                id: r.get(0)?,
                username: r.get(1)?,
                role_label: r.get(2)?,
                is_admin: r.get::<_, i64>(3)? == 1,
                is_moderator: r.get::<_, i64>(4)? == 1,
                is_banned: r.get::<_, i64>(5)? == 1,
                post_count: r.get(6)?,
                joined_display: format_joined_date(&joined_raw, &language),
            })
        })?;
        rows.collect()
    }
}

fn record_audit_log(
    conn: &Connection,
    actor_id: i64,
    action: &str,
    target_type: &str,
    target_id: i64,
    details: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO moderation_logs (actor_id, action, target_type, target_id, details, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            actor_id,
            action,
            target_type,
            target_id,
            details,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

fn load_post_reactions(conn: &Connection, post_id: i64) -> Result<Vec<ReactionCount>> {
    let ui = UiText::new(&db_language(conn));
    let defs = [
        ("like", "👍", ui.reaction_like),
        ("love", "❤️", ui.reaction_love),
        ("insight", "💡", ui.reaction_helpful),
    ];
    let mut out = Vec::with_capacity(defs.len());
    for (kind, emoji, label) in defs {
        let count: i64 = conn
            .query_row(
                "SELECT count FROM post_reactions WHERE post_id = ?1 AND kind = ?2",
                params![post_id, kind],
                |r| r.get(0),
            )
            .unwrap_or(0);
        out.push(ReactionCount {
            kind: kind.to_string(),
            emoji: emoji.to_string(),
            label: label.to_string(),
            count,
        });
    }
    Ok(out)
}

fn parse_age_hours(rfc3339: &str, now: DateTime<Utc>) -> f64 {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| (now - dt.with_timezone(&Utc)).num_minutes().max(1) as f64 / 60.0)
        .unwrap_or(24.0)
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
    ];
    let now = Utc::now().to_rfc3339();
    for &(version, name) in migrations {
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![version, name, now],
        )?;
    }
    Ok(())
}

fn db_language(conn: &Connection) -> String {
    conn.query_row(
        "SELECT value FROM forum_settings WHERE key = 'forum_language'",
        [],
        |r| r.get(0),
    )
    .unwrap_or_else(|_| "en".to_string())
}

#[cfg(test)]
mod tests {
    use super::Db;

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
}
