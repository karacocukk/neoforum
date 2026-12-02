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
use crate::mail::{
    api_key_setting_name, default_email_template, hash_token, is_api_provider,
    is_valid_template_key, normalize_mail_provider, normalize_mailgun_region,
    normalize_smtp_security, EmailTemplateRow, MailLogEntry, MailSettings, API_PROVIDERS,
    TEMPLATE_KEYS,
};
use crate::markdown::{plain_snippet, render_safe_markdown, slugify};
use crate::models::{
    AdminDashboardMetrics, AdminMemberRow, AuditLogEntry, BookmarkItem, Category, EditablePost,
    ForumExtendedSettings, ForumGroup, ForumStats, PostView, ProfilePostSummary, ReactionCount,
    ReportItem, SearchHit, SubforumLink, ThreadDetail, ThreadPreview, ThreadSummary, UserProfile,
};
use crate::permissions::{normalize_view_access, normalize_write_access, Actor};

pub type UserProfileBundle = (UserProfile, Vec<ThreadSummary>, Vec<ProfilePostSummary>);

#[derive(Debug, Clone)]
pub struct ProfileUpdate<'a> {
    pub new_avatar_url: Option<&'a str>,
    pub clear_avatar: bool,
    pub bio: &'a str,
    pub location: &'a str,
    pub website: &'a str,
    pub signature: &'a str,
}

#[derive(Debug, Clone)]
pub struct NodeInput<'a> {
    pub node_type: &'a str,
    pub parent_id: Option<i64>,
    pub name: &'a str,
    pub custom_slug: Option<&'a str>,
    pub description: &'a str,
    pub sort_order: Option<i64>,
    pub display_in_list: bool,
    pub allow_posting: bool,
    pub view_access: &'a str,
    pub post_access: &'a str,
    pub reply_access: &'a str,
    pub link_url: &'a str,
}

#[derive(Debug, Clone)]
pub struct MailSettingsUpdate<'a> {
    pub site_base_url: &'a str,
    pub provider: &'a str,
    pub from_name: &'a str,
    pub from_email: &'a str,
    pub reply_to: &'a str,
    pub smtp_host: &'a str,
    pub smtp_port: u16,
    pub smtp_security: &'a str,
    pub smtp_username: &'a str,
    pub smtp_password: &'a str,
    pub clear_smtp_password: bool,
    pub api_key: &'a str,
    pub clear_api_key: bool,
    pub mailgun_domain: &'a str,
    pub mailgun_region: &'a str,
    pub postmark_stream: &'a str,
    pub require_email_verification: bool,
    pub send_welcome_email: bool,
}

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

    pub fn forum_extended_settings(&self) -> ForumExtendedSettings {
        let conn = self.conn.lock().unwrap();
        let get_str = |key: &str, default: &str| -> String {
            conn.query_row(
                "SELECT value FROM forum_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| default.to_string())
        };
        let forum_name = get_str("forum_name", "NeoForum");
        let logo_url = get_str("forum_logo_url", "");
        let tagline = get_str("forum_tagline", "");
        let language = get_str("forum_language", "en");
        let registration_open = get_str("registration_open", "1") != "0";
        let announcement_text = get_str("announcement_text", "");
        let announcement_style = match get_str("announcement_style", "info").as_str() {
            "warning" => "warning".into(),
            _ => "info".into(),
        };
        let new_account_cooldown_mins = get_str("new_account_cooldown_mins", "0")
            .parse::<i64>()
            .unwrap_or(0)
            .clamp(0, 1440);
        ForumExtendedSettings {
            forum_name,
            logo_url,
            tagline,
            language,
            registration_open,
            announcement_text,
            announcement_style,
            new_account_cooldown_mins,
        }
    }

    pub fn save_extended_settings(
        &self,
        actor_id: i64,
        settings: &ForumExtendedSettings,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let upsert = |key: &str, value: &str| -> Result<()> {
            conn.execute(
                "INSERT INTO forum_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        };
        upsert("forum_name", settings.forum_name.trim())?;
        upsert("forum_logo_url", settings.logo_url.trim())?;
        upsert("forum_tagline", settings.tagline.trim())?;
        upsert("forum_language", settings.language.trim())?;
        upsert(
            "registration_open",
            if settings.registration_open { "1" } else { "0" },
        )?;
        upsert("announcement_text", settings.announcement_text.trim())?;
        let style = if settings.announcement_style == "warning" {
            "warning"
        } else {
            "info"
        };
        upsert("announcement_style", style)?;
        let cooldown = settings
            .new_account_cooldown_mins
            .clamp(0, 1440)
            .to_string();
        upsert("new_account_cooldown_mins", &cooldown)?;
        record_audit_log(
            &conn,
            actor_id,
            "update_settings",
            "settings",
            0,
            settings.forum_name.trim(),
        )?;
        Ok(())
    }

    pub fn registration_open(&self) -> bool {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'registration_open'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|v| v != "0")
            .unwrap_or(true)
    }

    pub fn new_account_cooldown_remaining_secs(&self, user_id: i64) -> Option<i64> {
        let conn = self.conn.lock().unwrap();
        let cooldown_mins: i64 = conn
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'new_account_cooldown_mins'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        if cooldown_mins <= 0 {
            return None;
        }
        let row: rusqlite::Result<(i64, i64, String)> = conn.query_row(
            "SELECT is_admin, COALESCE(is_moderator, 0), created_at FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let Ok((is_admin, is_mod, created_raw)) = row else {
            return None;
        };
        if is_admin == 1 || is_mod == 1 {
            return None;
        }
        let created = DateTime::parse_from_rfc3339(&created_raw)
            .ok()?
            .with_timezone(&Utc);
        let elapsed = (Utc::now() - created).num_seconds();
        let required = cooldown_mins * 60;
        if elapsed < required {
            Some(required - elapsed)
        } else {
            None
        }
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
        let now = Utc::now().to_rfc3339();
        let verified_at: Option<&str> = if is_admin { Some(&now) } else { None };
        conn.execute(
            "INSERT INTO users (username, email, password_hash, is_admin, initials, avatar_color, role_label, post_count, created_at, email_verified_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
            params![name, email.trim(), password_hash, is_admin as i64, initials, color, if is_admin { "Administrator" } else { "Member" }, now, verified_at],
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

    #[cfg(test)]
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

    pub fn create_node(&self, actor_id: i64, input: &NodeInput<'_>) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let node_type = match input.node_type {
            "category" => "category",
            "link" => "link",
            _ => "forum",
        };
        let parent_id = input.parent_id.filter(|&pid| {
            conn.query_row(
                "SELECT COUNT(*) FROM categories WHERE id = ?1 AND node_type != 'link'",
                params![pid],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
                > 0
        });
        let order: i64 = match input.sort_order {
            Some(v) if v >= 0 => v,
            _ => match parent_id {
                Some(pid) => conn.query_row(
                    "SELECT COALESCE(MAX(sort_order), 0) + 10 FROM categories WHERE parent_id = ?1",
                    params![pid],
                    |r| r.get(0),
                )?,
                None => conn.query_row(
                    "SELECT COALESCE(MAX(sort_order), 0) + 10 FROM categories WHERE parent_id IS NULL",
                    [],
                    |r| r.get(0),
                )?,
            },
        };
        let slug_source = input
            .custom_slug
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(input.name);
        let slug = slugify(slug_source);
        let view_access = normalize_view_access(input.view_access);
        let post_access = if node_type == "forum" {
            let normalized = normalize_write_access(input.post_access);
            if !input.allow_posting && normalized == "members" {
                "staff"
            } else {
                normalized
            }
        } else {
            "members"
        };
        let reply_access = if node_type == "forum" {
            normalize_write_access(input.reply_access)
        } else {
            "members"
        };
        let allow_posting = if node_type == "forum" && post_access == "members" {
            1
        } else {
            0
        };
        let link_url = if node_type == "link" {
            input.link_url.trim()
        } else {
            ""
        };
        conn.execute(
            "INSERT INTO categories (name, slug, description, icon, accent_color, sort_order, parent_id, node_type, display_in_list, allow_posting, view_access, post_access, reply_access, link_url)
             VALUES (?1, ?2, ?3, ?4, '#5273a3', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                input.name.trim(),
                slug,
                input.description.trim(),
                node_type,
                order,
                parent_id,
                node_type,
                if input.display_in_list { 1 } else { 0 },
                allow_posting,
                view_access,
                post_access,
                reply_access,
                link_url
            ],
        )?;
        let id = conn.last_insert_rowid();
        record_audit_log(
            &conn,
            actor_id,
            "create_category",
            "category",
            id,
            &format!("[{node_type}] {}", input.name.trim()),
        )?;
        Ok(id)
    }

    pub fn update_node(
        &self,
        actor_id: i64,
        category_id: i64,
        input: &NodeInput<'_>,
    ) -> Result<std::result::Result<bool, &'static str>> {
        let conn = self.conn.lock().unwrap();
        let node_type = match input.node_type {
            "category" => "category",
            "link" => "link",
            _ => "forum",
        };
        // Prevent converting a forum with threads into a non-forum
        if node_type != "forum" {
            let tc: i64 = conn.query_row(
                "SELECT COUNT(*) FROM threads WHERE category_id = ?1",
                params![category_id],
                |r| r.get(0),
            )?;
            if tc > 0 {
                return Ok(Err("has_threads"));
            }
        }
        // Prevent self-parenting or cycles
        let parent_id = if let Some(pid) = input.parent_id {
            if pid == category_id || is_descendant_of(&conn, pid, category_id)? {
                return Ok(Err("cycle"));
            }
            let valid: i64 = conn.query_row(
                "SELECT COUNT(*) FROM categories WHERE id = ?1 AND node_type != 'link'",
                params![pid],
                |r| r.get(0),
            )?;
            if valid == 0 {
                None
            } else {
                Some(pid)
            }
        } else {
            None
        };

        let slug_source = input
            .custom_slug
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(input.name);
        let slug = slugify(slug_source);
        let order = input.sort_order.unwrap_or(10).max(0);
        let view_access = normalize_view_access(input.view_access);
        let post_access = if node_type == "forum" {
            let normalized = normalize_write_access(input.post_access);
            if !input.allow_posting && normalized == "members" {
                "staff"
            } else {
                normalized
            }
        } else {
            "members"
        };
        let reply_access = if node_type == "forum" {
            normalize_write_access(input.reply_access)
        } else {
            "members"
        };
        let allow_posting = if node_type == "forum" && post_access == "members" {
            1
        } else {
            0
        };
        let link_url = if node_type == "link" {
            input.link_url.trim()
        } else {
            ""
        };
        let updated = conn.execute(
            "UPDATE categories
             SET name = ?1, slug = ?2, description = ?3, icon = ?4, sort_order = ?5,
                 parent_id = ?6, node_type = ?7, display_in_list = ?8, allow_posting = ?9,
                 view_access = ?10, post_access = ?11, reply_access = ?12, link_url = ?13
             WHERE id = ?14",
            params![
                input.name.trim(),
                slug,
                input.description.trim(),
                node_type,
                order,
                parent_id,
                node_type,
                if input.display_in_list { 1 } else { 0 },
                allow_posting,
                view_access,
                post_access,
                reply_access,
                link_url,
                category_id
            ],
        )?;
        if updated > 0 {
            record_audit_log(
                &conn,
                actor_id,
                "update_category",
                "category",
                category_id,
                &format!("[{node_type}] {}", input.name.trim()),
            )?;
        }
        Ok(Ok(updated > 0))
    }

    pub fn move_category_order(
        &self,
        actor_id: i64,
        category_id: i64,
        direction: &str,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let parent_res: rusqlite::Result<Option<i64>> = conn.query_row(
            "SELECT parent_id FROM categories WHERE id = ?1",
            params![category_id],
            |r| r.get(0),
        );
        let parent_id = match parent_res {
            Ok(p) => p,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(false),
            Err(e) => return Err(e),
        };
        let mut items: Vec<(i64, String)> = match parent_id {
            Some(pid) => {
                let mut stmt = conn.prepare(
                    "SELECT id, name FROM categories WHERE parent_id = ?1 ORDER BY sort_order ASC, id ASC",
                )?;
                let rows = stmt
                    .query_map(params![pid], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<Vec<_>>>()?;
                rows
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, name FROM categories WHERE parent_id IS NULL ORDER BY sort_order ASC, id ASC",
                )?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<Vec<_>>>()?;
                rows
            }
        };
        let Some(pos) = items.iter().position(|(id, _)| *id == category_id) else {
            return Ok(false);
        };
        let target_pos = match direction {
            "up" if pos > 0 => pos - 1,
            "down" if pos + 1 < items.len() => pos + 1,
            _ => return Ok(false),
        };
        let moved_name = items[pos].1.clone();
        items.swap(pos, target_pos);
        for (idx, (id, _)) in items.iter().enumerate() {
            conn.execute(
                "UPDATE categories SET sort_order = ?1 WHERE id = ?2",
                params![((idx + 1) * 10) as i64, id],
            )?;
        }
        record_audit_log(
            &conn,
            actor_id,
            "reorder_category",
            "category",
            category_id,
            &format!("{moved_name} ({direction})"),
        )?;
        Ok(true)
    }

    pub fn delete_category(
        &self,
        actor_id: i64,
        category_id: i64,
        move_to_category_id: Option<i64>,
    ) -> Result<std::result::Result<(), &'static str>> {
        let mut conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, Option<i64>)> = conn.query_row(
            "SELECT name, parent_id FROM categories WHERE id = ?1",
            params![category_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        let (cat_name, parent_id) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(Err("not_found")),
            Err(e) => return Err(e),
        };
        let thread_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE category_id = ?1",
            params![category_id],
            |r| r.get(0),
        )?;
        let tx = conn.transaction()?;
        if thread_count > 0 {
            let Some(target_id) = move_to_category_id.filter(|id| *id != category_id) else {
                return Ok(Err("has_threads"));
            };
            let target_exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM categories WHERE id = ?1 AND node_type = 'forum'",
                params![target_id],
                |r| r.get(0),
            )?;
            if target_exists == 0 {
                return Ok(Err("invalid_target"));
            }
            tx.execute(
                "UPDATE threads SET category_id = ?1 WHERE category_id = ?2",
                params![target_id, category_id],
            )?;
        }
        // Promote direct child nodes up to this node's parent so nothing becomes orphaned
        tx.execute(
            "UPDATE categories SET parent_id = ?1 WHERE parent_id = ?2",
            params![parent_id, category_id],
        )?;
        tx.execute("DELETE FROM categories WHERE id = ?1", params![category_id])?;
        record_audit_log(
            &tx,
            actor_id,
            "delete_category",
            "category",
            category_id,
            &cat_name,
        )?;
        tx.commit()?;
        Ok(Ok(()))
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
        let site_tagline: String = conn
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'forum_tagline'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let announcement_text: String = conn
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'announcement_text'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let announcement_style: String = conn
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'announcement_style'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "info".into());
        Ok(ForumStats {
            total_threads,
            total_posts,
            total_users,
            unanswered_threads,
            site_tagline,
            announcement_text,
            announcement_style,
        })
    }

    pub fn list_categories(&self) -> Result<Vec<Category>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "
            SELECT
                c.id, c.parent_id, COALESCE(c.node_type, 'forum'), c.name, c.slug, c.description,
                c.icon, c.accent_color, c.sort_order,
                COALESCE(c.display_in_list, 1), COALESCE(c.allow_posting, 1),
                COALESCE(c.view_access, 'everyone'), COALESCE(c.post_access, 'members'), COALESCE(c.reply_access, 'members'),
                COALESCE(c.link_url, ''),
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

        let flat: Vec<Category> = stmt
            .query_map([], |row| {
                let latest_slug: Option<String> = row.get(18)?;
                let latest_at: Option<String> = row.get(19)?;
                Ok(Category {
                    id: row.get(0)?,
                    parent_id: row.get(1)?,
                    node_type: row.get(2)?,
                    name: row.get(3)?,
                    slug: row.get(4)?,
                    description: row.get(5)?,
                    icon: row.get(6)?,
                    accent_color: row.get(7)?,
                    sort_order: row.get(8)?,
                    display_in_list: row.get::<_, i64>(9)? != 0,
                    allow_posting: row.get::<_, i64>(10)? != 0,
                    view_access: row.get(11)?,
                    post_access: row.get(12)?,
                    reply_access: row.get(13)?,
                    link_url: row.get(14)?,
                    depth: 0,
                    subforums: Vec::new(),
                    thread_count: row.get(15)?,
                    post_count: row.get(16)?,
                    latest_thread_title: row.get(17)?,
                    latest_thread_url: latest_slug.map(|s| format!("/threads/{}/", s)),
                    latest_post_ago: latest_at.map(|ts| format_relative_time(&ts, &language)),
                    latest_poster_name: row.get(20)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        Ok(build_depth_first_tree(flat))
    }

    pub fn visible_category_ids_for(&self, actor: Actor) -> Result<HashSet<i64>> {
        let all = self.list_categories()?;
        Ok(filter_visible_nodes(&all, actor)
            .into_iter()
            .map(|c| c.id)
            .collect())
    }

    pub fn list_categories_for(&self, actor: Actor) -> Result<Vec<Category>> {
        let all = self.list_categories()?;
        let filtered = filter_visible_nodes(&all, actor);
        Ok(build_depth_first_tree(filtered))
    }

    #[cfg(test)]
    pub fn list_forum_groups(&self) -> Result<Vec<ForumGroup>> {
        self.list_forum_groups_for(Actor {
            user_id: Some(1),
            is_admin: true,
            is_moderator: false,
            is_banned: false,
        })
    }

    pub fn list_forum_groups_for(&self, actor: Actor) -> Result<Vec<ForumGroup>> {
        let all = self.list_categories_for(actor)?;
        let visible: Vec<Category> = all.into_iter().filter(|c| c.display_in_list).collect();
        let mut groups = Vec::new();
        let mut ungrouped = Vec::new();

        for node in &visible {
            if node.parent_id.is_none() && !node.is_category() {
                ungrouped.push(node.clone());
            }
        }
        if !ungrouped.is_empty() {
            groups.push(ForumGroup {
                category: None,
                forums: ungrouped,
            });
        }

        for node in &visible {
            if node.parent_id.is_none() && node.is_category() {
                let children: Vec<Category> = visible
                    .iter()
                    .filter(|c| c.parent_id == Some(node.id))
                    .cloned()
                    .collect();
                groups.push(ForumGroup {
                    category: Some(node.clone()),
                    forums: children,
                });
            }
        }
        Ok(groups)
    }

    pub fn list_child_nodes_for(&self, parent_id: i64, actor: Actor) -> Result<Vec<Category>> {
        let all = self.list_categories_for(actor)?;
        Ok(all
            .into_iter()
            .filter(|c| c.parent_id == Some(parent_id) && c.display_in_list)
            .collect())
    }

    pub fn list_postable_forums_for(&self, actor: Actor) -> Result<Vec<Category>> {
        let all = self.list_categories_for(actor)?;
        Ok(all
            .into_iter()
            .filter(|c| c.is_forum() && actor.can_write_access(&c.post_access))
            .collect())
    }

    pub fn can_view_category(&self, category_id: i64, actor: Actor) -> Result<bool> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(visible.contains(&category_id))
    }

    #[cfg(test)]
    pub fn can_post_in_category(&self, category_id: i64, can_moderate: bool) -> Result<bool> {
        let actor = Actor {
            user_id: Some(1),
            is_admin: can_moderate,
            is_moderator: can_moderate,
            is_banned: false,
        };
        self.can_post_in_category_for(category_id, actor)
    }

    pub fn can_post_in_category_for(&self, category_id: i64, actor: Actor) -> Result<bool> {
        let visible = self.list_categories_for(actor)?;
        Ok(visible
            .into_iter()
            .find(|c| c.id == category_id)
            .is_some_and(|c| c.is_forum() && actor.can_write_access(&c.post_access)))
    }

    pub fn can_reply_in_thread_for(
        &self,
        thread_id: i64,
        actor: Actor,
    ) -> Result<Option<(bool, bool)>> {
        let category_id: Option<i64> = {
            let conn = self.conn.lock().unwrap();
            match conn.query_row(
                "SELECT category_id FROM threads WHERE id = ?1",
                params![thread_id],
                |r| r.get(0),
            ) {
                Ok(id) => Some(id),
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                Err(e) => return Err(e),
            }
        };
        let Some(cat_id) = category_id else {
            return Ok(None);
        };
        let visible = self.list_categories_for(actor)?;
        let Some(cat) = visible.into_iter().find(|c| c.id == cat_id) else {
            return Ok(Some((false, false)));
        };
        Ok(Some((true, actor.can_write_access(&cat.reply_access))))
    }

    pub fn can_view_thread(&self, thread_id: i64, actor: Actor) -> Result<bool> {
        Ok(self
            .can_reply_in_thread_for(thread_id, actor)?
            .is_some_and(|(can_view, _)| can_view))
    }

    pub fn can_view_post(&self, post_id: i64, actor: Actor) -> Result<bool> {
        let thread_id: Option<i64> = {
            let conn = self.conn.lock().unwrap();
            match conn.query_row(
                "SELECT thread_id FROM posts WHERE id = ?1",
                params![post_id],
                |r| r.get(0),
            ) {
                Ok(id) => Some(id),
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                Err(e) => return Err(e),
            }
        };
        match thread_id {
            Some(tid) => self.can_view_thread(tid, actor),
            None => Ok(false),
        }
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

    pub fn list_trending_for(
        &self,
        category_slug: Option<&str>,
        actor: Actor,
    ) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        let all = self
            .fetch_all_thread_summaries(category_slug)?
            .into_iter()
            .filter(|t| visible.contains(&t.category_id))
            .collect::<Vec<_>>();
        Ok(rank_trending_threads(all))
    }

    pub fn list_new_posts(&self) -> Result<Vec<ThreadSummary>> {
        self.fetch_all_thread_summaries(None)
    }

    pub fn list_new_posts_for(&self, actor: Actor) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(self
            .fetch_all_thread_summaries(None)?
            .into_iter()
            .filter(|t| visible.contains(&t.category_id))
            .collect())
    }

    pub fn list_unanswered_for(&self, actor: Actor) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(self
            .fetch_all_thread_summaries(None)?
            .into_iter()
            .filter(|t| t.reply_count == 0 && visible.contains(&t.category_id))
            .map(|mut t| {
                t.needs_reply_slot = true;
                t
            })
            .collect())
    }

    pub fn list_wikiposts_for(&self, actor: Actor) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(self
            .fetch_all_thread_summaries(None)?
            .into_iter()
            .filter(|t| t.is_wiki && visible.contains(&t.category_id))
            .collect())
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

    pub fn search_fts_for(&self, query: &str, actor: Actor) -> Result<Vec<SearchHit>> {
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
        let visible = self.visible_category_ids_for(actor)?;
        let fts_query = cleaned.join(" ");
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT DISTINCT t.id, t.title, t.slug, c.name, p.body_md, t.reply_count, c.id
            FROM threads_fts f
            JOIN threads t ON t.id = f.thread_id
            JOIN categories c ON c.id = t.category_id
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
            WHERE threads_fts MATCH ?1
            ORDER BY bm25(threads_fts)
            LIMIT 24
            ",
        )?;

        let rows = stmt.query_map(params![fts_query], |r| {
            let md: String = r.get(4)?;
            let cat_id: i64 = r.get(6)?;
            Ok((
                cat_id,
                SearchHit {
                    thread_id: r.get(0)?,
                    title: r.get(1)?,
                    slug: r.get(2)?,
                    category_name: r.get(3)?,
                    snippet: plain_snippet(&md, 115),
                    reply_count: r.get(5)?,
                },
            ))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let (cat_id, hit) = row?;
            if visible.contains(&cat_id) {
                out.push(hit);
                if out.len() >= 8 {
                    break;
                }
            }
        }
        Ok(out)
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
        let (rows, _) = self.list_audit_logs_filtered("all", 0, limit)?;
        Ok(rows)
    }

    pub fn list_audit_logs_filtered(
        &self,
        filter: &str,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<AuditLogEntry>, usize)> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let where_clause = match filter {
            "moderation" => "WHERE m.action IN ('pin_thread','unpin_thread','lock_thread','unlock_thread','delete_thread','delete_post','edit_post','resolve_report','dismiss_report')",
            "members" => "WHERE m.action IN ('grant_moderator','revoke_moderator','ban_user','unban_user','revoke_sessions')",
            "settings" => "WHERE m.action IN ('update_settings','create_category','update_category','reorder_category','delete_category','purge_sessions')",
            _ => "",
        };
        let count_sql = format!("SELECT COUNT(*) FROM moderation_logs m {where_clause}");
        let total: i64 = conn.query_row(&count_sql, [], |r| r.get(0))?;

        let sql = format!(
            "SELECT m.id, u.username, m.action, m.target_type, m.target_id, m.details, m.created_at
             FROM moderation_logs m
             JOIN users u ON u.id = m.actor_id
             {where_clause}
             ORDER BY m.id DESC
             LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![limit as i64, offset as i64], |r| {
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
            })?
            .collect::<Result<Vec<_>>>()?;
        Ok((rows, total.max(0) as usize))
    }

    #[cfg(test)]
    pub fn get_user_profile(&self, username: &str) -> Result<Option<UserProfileBundle>> {
        self.get_user_profile_for(
            username,
            Actor {
                user_id: Some(1),
                is_admin: true,
                is_moderator: false,
                is_banned: false,
            },
        )
    }

    pub fn get_user_profile_for(
        &self,
        username: &str,
        viewer: Actor,
    ) -> Result<Option<UserProfileBundle>> {
        let visible_cats = self.visible_category_ids_for(viewer)?;
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let now = Utc::now().to_rfc3339();
        struct RawProfileRow {
            id: i64,
            uname: String,
            email: String,
            initials: String,
            avatar_color: String,
            avatar_url: String,
            bio: String,
            location: String,
            website: String,
            role_label: String,
            is_admin: bool,
            is_moderator: bool,
            is_banned: bool,
            email_verified: bool,
            signature: Option<String>,
            joined_raw: String,
            post_count: i64,
        }
        let row: rusqlite::Result<RawProfileRow> = conn.query_row(
            "SELECT id, username, COALESCE(email, ''), initials, avatar_color,
                    COALESCE(avatar_url, ''), COALESCE(bio, ''), COALESCE(location, ''), COALESCE(website, ''),
                    role_label, is_admin, COALESCE(is_moderator, 0), COALESCE(is_banned, 0),
                    email_verified_at, signature, created_at, post_count
             FROM users WHERE username = ?1 COLLATE NOCASE",
            params![username.trim()],
            |r| {
                let verified_at: Option<String> = r.get(13)?;
                Ok(RawProfileRow {
                    id: r.get(0)?,
                    uname: r.get(1)?,
                    email: r.get(2)?,
                    initials: r.get(3)?,
                    avatar_color: r.get(4)?,
                    avatar_url: r.get(5)?,
                    bio: r.get(6)?,
                    location: r.get(7)?,
                    website: r.get(8)?,
                    role_label: r.get(9)?,
                    is_admin: r.get::<_, i64>(10)? == 1,
                    is_moderator: r.get::<_, i64>(11)? == 1,
                    is_banned: r.get::<_, i64>(12)? == 1,
                    email_verified: verified_at.as_deref().is_some_and(|s| !s.is_empty()),
                    signature: r.get(14)?,
                    joined_raw: r.get(15)?,
                    post_count: r.get(16)?,
                })
            },
        );
        let RawProfileRow {
            id,
            uname,
            email,
            initials,
            avatar_color,
            avatar_url,
            bio,
            location,
            website,
            role_label,
            is_admin,
            is_moderator,
            is_banned,
            email_verified,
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
        let active_sessions: i64 = conn.query_row(
            "SELECT COUNT(*) FROM user_sessions WHERE user_id = ?1 AND expires_at > ?2",
            params![id, now],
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
             LIMIT 30",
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
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|t| visible_cats.contains(&t.category_id))
            .take(15)
            .collect();

        let mut p_stmt = conn.prepare(
            "SELECT p.id, p.thread_id, t.title, t.slug, p.post_number, p.body_md, p.created_at, t.category_id
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.author_id = ?1
             ORDER BY p.created_at DESC
             LIMIT 30",
        )?;
        let recent_posts: Vec<ProfilePostSummary> = p_stmt
            .query_map(params![id], |r| {
                let md: String = r.get(5)?;
                let created_raw: String = r.get(6)?;
                let cat_id: i64 = r.get(7)?;
                Ok((
                    cat_id,
                    ProfilePostSummary {
                        post_id: r.get(0)?,
                        thread_id: r.get(1)?,
                        thread_title: r.get(2)?,
                        thread_slug: r.get(3)?,
                        post_number: r.get(4)?,
                        snippet: plain_snippet(&md, 140),
                        created_ago: format_relative_time(&created_raw, &language),
                    },
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, _)| visible_cats.contains(cat_id))
            .map(|(_, p)| p)
            .take(15)
            .collect();

        Ok(Some((
            UserProfile {
                id,
                username: uname,
                email,
                initials,
                avatar_color,
                avatar_url,
                bio,
                location,
                website,
                role_label,
                is_admin,
                is_moderator,
                is_banned,
                email_verified,
                signature,
                joined_display: format_joined_date(&joined_raw, &language),
                post_count,
                thread_count,
                active_sessions,
            },
            threads,
            recent_posts,
        )))
    }

    pub fn get_account_profile(&self, user_id: i64) -> Result<Option<UserProfile>> {
        let username: rusqlite::Result<String> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT username FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )
        };
        let username = match username {
            Ok(u) => u,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let self_actor = Actor {
            user_id: Some(user_id),
            is_admin: true,
            is_moderator: false,
            is_banned: false,
        };
        Ok(self
            .get_user_profile_for(&username, self_actor)?
            .map(|(p, _, _)| p))
    }

    pub fn update_user_profile(&self, user_id: i64, update: &ProfileUpdate<'_>) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let sig_trimmed = update.signature.trim();
        let sig_val: Option<&str> = if sig_trimmed.is_empty() {
            None
        } else {
            Some(sig_trimmed)
        };
        if update.clear_avatar {
            conn.execute(
                "UPDATE users SET avatar_url = '', bio = ?1, location = ?2, website = ?3, signature = ?4 WHERE id = ?5",
                params![
                    update.bio.trim(),
                    update.location.trim(),
                    update.website.trim(),
                    sig_val,
                    user_id
                ],
            )?;
        } else if let Some(url) = update.new_avatar_url {
            conn.execute(
                "UPDATE users SET avatar_url = ?1, bio = ?2, location = ?3, website = ?4, signature = ?5 WHERE id = ?6",
                params![
                    url.trim(),
                    update.bio.trim(),
                    update.location.trim(),
                    update.website.trim(),
                    sig_val,
                    user_id
                ],
            )?;
        } else {
            conn.execute(
                "UPDATE users SET bio = ?1, location = ?2, website = ?3, signature = ?4 WHERE id = ?5",
                params![
                    update.bio.trim(),
                    update.location.trim(),
                    update.website.trim(),
                    sig_val,
                    user_id
                ],
            )?;
        }
        Ok(())
    }

    pub fn update_user_email(
        &self,
        user_id: i64,
        current_password: &str,
        new_email: &str,
    ) -> Result<std::result::Result<(), &'static str>> {
        let conn = self.conn.lock().unwrap();
        let hash_opt: Option<String> = conn.query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )?;
        let Some(hash_str) = hash_opt else {
            return Ok(Err("wrong_password"));
        };
        let Ok(parsed) = PasswordHash::new(&hash_str) else {
            return Ok(Err("wrong_password"));
        };
        if Argon2::default()
            .verify_password(current_password.as_bytes(), &parsed)
            .is_err()
        {
            return Ok(Err("wrong_password"));
        }
        match conn.execute(
            "UPDATE users SET email = ?1, email_verified_at = NULL WHERE id = ?2",
            params![new_email.trim(), user_id],
        ) {
            Ok(_) => Ok(Ok(())),
            Err(rusqlite::Error::SqliteFailure(_, _)) => Ok(Err("email_taken")),
            Err(e) => Err(e),
        }
    }

    pub fn change_user_password(
        &self,
        user_id: i64,
        current_token: &str,
        current_password: &str,
        new_password: &str,
    ) -> Result<std::result::Result<(), &'static str>> {
        let conn = self.conn.lock().unwrap();
        let hash_opt: Option<String> = conn.query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )?;
        let Some(hash_str) = hash_opt else {
            return Ok(Err("wrong_password"));
        };
        let Ok(parsed) = PasswordHash::new(&hash_str) else {
            return Ok(Err("wrong_password"));
        };
        if Argon2::default()
            .verify_password(current_password.as_bytes(), &parsed)
            .is_err()
        {
            return Ok(Err("wrong_password"));
        }
        let new_hash = Argon2::default()
            .hash_password(new_password.as_bytes())
            .map_err(|_| rusqlite::Error::InvalidParameterName("password hashing failed".into()))?
            .to_string();
        conn.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![new_hash, user_id],
        )?;
        // Revoke all other active sessions on password change
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1 AND token != ?2",
            params![user_id, current_token],
        )?;
        Ok(Ok(()))
    }

    pub fn revoke_other_user_sessions(&self, user_id: i64, current_token: &str) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1 AND token != ?2",
            params![user_id, current_token],
        )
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
        self.list_reports_filtered("open", limit)
    }

    pub fn list_reports_filtered(&self, status: &str, limit: usize) -> Result<Vec<ReportItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let status_filter = match status {
            "resolved" => Some("resolved"),
            "dismissed" => Some("dismissed"),
            "all" => None,
            _ => Some("open"),
        };
        let mut out = Vec::new();
        if let Some(st) = status_filter {
            let mut stmt = conn.prepare(
                "SELECT r.id, r.post_id, p.thread_id, t.title, pa.username, p.author_id, rep.username, p.body_md, r.status, r.created_at
                 FROM post_reports r
                 JOIN posts p ON p.id = r.post_id
                 JOIN threads t ON t.id = p.thread_id
                 JOIN users pa ON pa.id = p.author_id
                 JOIN users rep ON rep.id = r.reporter_id
                 WHERE r.status = ?1
                 ORDER BY r.id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![st, limit as i64], |r| {
                let md: String = r.get(7)?;
                let created_raw: String = r.get(9)?;
                Ok(ReportItem {
                    id: r.get(0)?,
                    post_id: r.get(1)?,
                    thread_id: r.get(2)?,
                    thread_title: r.get(3)?,
                    post_author: r.get(4)?,
                    post_author_id: r.get(5)?,
                    reporter_name: r.get(6)?,
                    snippet: plain_snippet(&md, 140),
                    status: r.get(8)?,
                    created_ago: format_relative_time(&created_raw, &language),
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT r.id, r.post_id, p.thread_id, t.title, pa.username, p.author_id, rep.username, p.body_md, r.status, r.created_at
                 FROM post_reports r
                 JOIN posts p ON p.id = r.post_id
                 JOIN threads t ON t.id = p.thread_id
                 JOIN users pa ON pa.id = p.author_id
                 JOIN users rep ON rep.id = r.reporter_id
                 ORDER BY r.id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit as i64], |r| {
                let md: String = r.get(7)?;
                let created_raw: String = r.get(9)?;
                Ok(ReportItem {
                    id: r.get(0)?,
                    post_id: r.get(1)?,
                    thread_id: r.get(2)?,
                    thread_title: r.get(3)?,
                    post_author: r.get(4)?,
                    post_author_id: r.get(5)?,
                    reporter_name: r.get(6)?,
                    snippet: plain_snippet(&md, 140),
                    status: r.get(8)?,
                    created_ago: format_relative_time(&created_raw, &language),
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn delete_post_and_resolve_report(&self, report_id: i64, actor_id: i64) -> Result<bool> {
        let info: Option<(i64, i64, i64)> = {
            let conn = self.conn.lock().unwrap();
            let res: rusqlite::Result<(i64, i64, i64)> = conn.query_row(
                "SELECT r.post_id, p.thread_id, p.post_number
                 FROM post_reports r
                 JOIN posts p ON p.id = r.post_id
                 WHERE r.id = ?1 AND r.status = 'open'",
                params![report_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            );
            match res {
                Ok(v) => Some(v),
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                Err(e) => return Err(e),
            }
        };
        let Some((post_id, thread_id, post_number)) = info else {
            return Ok(false);
        };
        // Mark resolved before deleting (post deletion cascades post_reports)
        self.resolve_report(report_id, actor_id, "resolved")?;
        if post_number == 1 {
            let _ = self.delete_thread(thread_id, actor_id)?;
        } else {
            let _ = self.delete_post(post_id, actor_id)?;
        }
        Ok(true)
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

    pub fn list_members_filtered(
        &self,
        query: &str,
        filter: &str,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<AdminMemberRow>, usize)> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let now = Utc::now().to_rfc3339();
        let q = query.trim();
        let like = format!("%{q}%");
        let role_clause = match filter {
            "staff" => "(u.is_admin = 1 OR COALESCE(u.is_moderator, 0) = 1)",
            "moderators" => "COALESCE(u.is_moderator, 0) = 1",
            "banned" => "COALESCE(u.is_banned, 0) = 1",
            _ => "1 = 1",
        };
        let search_clause = if q.is_empty() {
            "1 = 1"
        } else {
            "(u.username LIKE ?1 OR COALESCE(u.email, '') LIKE ?1)"
        };

        let count_sql =
            format!("SELECT COUNT(*) FROM users u WHERE {role_clause} AND {search_clause}");
        let total: i64 = if q.is_empty() {
            conn.query_row(&count_sql, [], |r| r.get(0))?
        } else {
            conn.query_row(&count_sql, params![like], |r| r.get(0))?
        };

        let mut out = Vec::new();
        if q.is_empty() {
            let sql = format!(
                "SELECT u.id, u.username, COALESCE(u.email, ''), u.initials, u.avatar_color,
                        u.role_label, u.is_admin, COALESCE(u.is_moderator, 0), COALESCE(u.is_banned, 0),
                        u.email_verified_at, u.post_count, u.created_at,
                        (SELECT COUNT(*) FROM user_sessions s WHERE s.user_id = u.id AND s.expires_at > ?1) AS active_sessions
                 FROM users u
                 WHERE {role_clause}
                 ORDER BY u.is_admin DESC, u.is_moderator DESC, u.id ASC
                 LIMIT ?2 OFFSET ?3"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![now, limit as i64, offset as i64], |r| {
                let verified_at: Option<String> = r.get(9)?;
                let joined_raw: String = r.get(11)?;
                Ok(AdminMemberRow {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    email: r.get(2)?,
                    initials: r.get(3)?,
                    avatar_color: r.get(4)?,
                    role_label: r.get(5)?,
                    is_admin: r.get::<_, i64>(6)? == 1,
                    is_moderator: r.get::<_, i64>(7)? == 1,
                    is_banned: r.get::<_, i64>(8)? == 1,
                    email_verified: verified_at.as_deref().is_some_and(|s| !s.is_empty()),
                    post_count: r.get(10)?,
                    active_sessions: r.get(12)?,
                    joined_display: format_joined_date(&joined_raw, &language),
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let sql = format!(
                "SELECT u.id, u.username, COALESCE(u.email, ''), u.initials, u.avatar_color,
                        u.role_label, u.is_admin, COALESCE(u.is_moderator, 0), COALESCE(u.is_banned, 0),
                        u.email_verified_at, u.post_count, u.created_at,
                        (SELECT COUNT(*) FROM user_sessions s WHERE s.user_id = u.id AND s.expires_at > ?2) AS active_sessions
                 FROM users u
                 WHERE {role_clause} AND (u.username LIKE ?1 OR COALESCE(u.email, '') LIKE ?1)
                 ORDER BY u.is_admin DESC, u.is_moderator DESC, u.id ASC
                 LIMIT ?3 OFFSET ?4"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![like, now, limit as i64, offset as i64], |r| {
                let verified_at: Option<String> = r.get(9)?;
                let joined_raw: String = r.get(11)?;
                Ok(AdminMemberRow {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    email: r.get(2)?,
                    initials: r.get(3)?,
                    avatar_color: r.get(4)?,
                    role_label: r.get(5)?,
                    is_admin: r.get::<_, i64>(6)? == 1,
                    is_moderator: r.get::<_, i64>(7)? == 1,
                    is_banned: r.get::<_, i64>(8)? == 1,
                    email_verified: verified_at.as_deref().is_some_and(|s| !s.is_empty()),
                    post_count: r.get(10)?,
                    active_sessions: r.get(12)?,
                    joined_display: format_joined_date(&joined_raw, &language),
                })
            })?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok((out, total.max(0) as usize))
    }

    pub fn revoke_user_sessions(
        &self,
        target_user_id: i64,
        actor_id: i64,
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
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![target_user_id],
        )?;
        record_audit_log(
            &conn,
            actor_id,
            "revoke_sessions",
            "user",
            target_user_id,
            &username,
        )?;
        Ok(Some(username))
    }

    pub fn admin_dashboard_metrics(&self) -> Result<AdminDashboardMetrics> {
        let conn = self.conn.lock().unwrap();
        let since_7d = (Utc::now() - Duration::days(7)).to_rfc3339();
        let now = Utc::now().to_rfc3339();
        let total_users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let new_users_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM users WHERE created_at >= ?1",
            params![since_7d],
            |r| r.get(0),
        )?;
        let total_threads: i64 =
            conn.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?;
        let new_threads_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE created_at >= ?1",
            params![since_7d],
            |r| r.get(0),
        )?;
        let total_posts: i64 = conn.query_row("SELECT COUNT(*) FROM posts", [], |r| r.get(0))?;
        let total_categories: i64 =
            conn.query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
        let open_reports: i64 = conn.query_row(
            "SELECT COUNT(*) FROM post_reports WHERE status = 'open'",
            [],
            |r| r.get(0),
        )?;
        let banned_users: i64 = conn.query_row(
            "SELECT COUNT(*) FROM users WHERE COALESCE(is_banned, 0) = 1",
            [],
            |r| r.get(0),
        )?;
        let active_sessions: i64 = conn.query_row(
            "SELECT COUNT(*) FROM user_sessions WHERE expires_at > ?1",
            params![now],
            |r| r.get(0),
        )?;
        Ok(AdminDashboardMetrics {
            total_users,
            new_users_7d,
            total_threads,
            new_threads_7d,
            total_posts,
            total_categories,
            open_reports,
            banned_users,
            active_sessions,
        })
    }

    pub fn count_sessions_health(&self) -> Result<(i64, i64)> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        let active: i64 = conn.query_row(
            "SELECT COUNT(*) FROM user_sessions WHERE expires_at > ?1",
            params![now],
            |r| r.get(0),
        )?;
        let expired: i64 = conn.query_row(
            "SELECT COUNT(*) FROM user_sessions WHERE expires_at <= ?1",
            params![now],
            |r| r.get(0),
        )?;
        Ok((active, expired))
    }

    pub fn purge_expired_sessions(&self, actor_id: i64) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        let removed = conn.execute(
            "DELETE FROM user_sessions WHERE expires_at <= ?1",
            params![now],
        )?;
        record_audit_log(
            &conn,
            actor_id,
            "purge_sessions",
            "system",
            0,
            &format!("{removed} expired"),
        )?;
        Ok(removed)
    }

    pub fn mail_settings(&self) -> MailSettings {
        let conn = self.conn.lock().unwrap();
        let get = |key: &str, default: &str| -> String {
            conn.query_row(
                "SELECT value FROM forum_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| default.to_string())
        };
        let forum_name = get("forum_name", "NeoForum");
        let from_name = get("mail_from_name", "");
        let port = get("smtp_port", "587")
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .unwrap_or(587);
        let provider = normalize_mail_provider(&get("mail_provider", "disabled"));
        let get_provider_key = |p: &str| -> String {
            let primary = api_key_setting_name(p)
                .map(|k| get(k, ""))
                .unwrap_or_default();
            if !primary.trim().is_empty() {
                primary
            } else if p == "resend" {
                get("resend_api_key", "")
            } else {
                String::new()
            }
        };
        let saved_api_providers = API_PROVIDERS
            .iter()
            .filter(|&&p| !get_provider_key(p).trim().is_empty())
            .map(|&p| p.to_string())
            .collect::<Vec<_>>();
        let api_key = if is_api_provider(provider) {
            get_provider_key(provider)
        } else {
            String::new()
        };
        MailSettings {
            site_base_url: get("site_base_url", ""),
            provider: provider.to_string(),
            from_name: if from_name.is_empty() {
                forum_name
            } else {
                from_name
            },
            from_email: get("mail_from_email", ""),
            reply_to: get("mail_reply_to", ""),
            smtp_host: get("smtp_host", ""),
            smtp_port: port,
            smtp_security: normalize_smtp_security(&get("smtp_security", "starttls")).to_string(),
            smtp_username: get("smtp_username", ""),
            smtp_password: get("smtp_password", ""),
            api_key,
            saved_api_providers,
            mailgun_domain: get("mail_mailgun_domain", ""),
            mailgun_region: normalize_mailgun_region(&get("mail_mailgun_region", "us")).to_string(),
            postmark_stream: get("mail_postmark_stream", ""),
            require_email_verification: get("require_email_verification", "0") == "1",
            send_welcome_email: get("send_welcome_email", "0") == "1",
        }
    }

    pub fn update_mail_settings(
        &self,
        actor_id: i64,
        update: &MailSettingsUpdate<'_>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let provider = normalize_mail_provider(update.provider);
        let smtp_security = normalize_smtp_security(update.smtp_security);
        let mailgun_region = normalize_mailgun_region(update.mailgun_region);
        let smtp_port = if update.smtp_port == 0 {
            587
        } else {
            update.smtp_port
        };
        let upsert = |key: &str, val: &str| -> Result<()> {
            conn.execute(
                "INSERT INTO forum_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, val],
            )?;
            Ok(())
        };

        upsert(
            "site_base_url",
            update.site_base_url.trim().trim_end_matches('/'),
        )?;
        upsert("mail_provider", provider)?;
        upsert("mail_from_name", update.from_name.trim())?;
        upsert("mail_from_email", update.from_email.trim())?;
        upsert("mail_reply_to", update.reply_to.trim())?;
        upsert("smtp_host", update.smtp_host.trim())?;
        upsert("smtp_port", &smtp_port.to_string())?;
        upsert("smtp_security", smtp_security)?;
        upsert("smtp_username", update.smtp_username.trim())?;
        if update.clear_smtp_password {
            upsert("smtp_password", "")?;
        } else if !update.smtp_password.is_empty() {
            upsert("smtp_password", update.smtp_password)?;
        }
        if let Some(key_name) = api_key_setting_name(provider) {
            if update.clear_api_key {
                upsert(key_name, "")?;
                if provider == "resend" {
                    upsert("resend_api_key", "")?;
                }
            } else if !update.api_key.trim().is_empty() {
                upsert(key_name, update.api_key.trim())?;
                if provider == "resend" {
                    upsert("resend_api_key", "")?;
                }
            }
        }
        upsert("mail_mailgun_domain", update.mailgun_domain.trim())?;
        upsert("mail_mailgun_region", mailgun_region)?;
        upsert("mail_postmark_stream", update.postmark_stream.trim())?;
        upsert(
            "require_email_verification",
            if update.require_email_verification {
                "1"
            } else {
                "0"
            },
        )?;
        upsert(
            "send_welcome_email",
            if update.send_welcome_email { "1" } else { "0" },
        )?;

        record_audit_log(
            &conn,
            actor_id,
            "update_mail_settings",
            "settings",
            0,
            &format!("provider={provider}"),
        )?;
        Ok(())
    }

    pub fn get_email_template(&self, key: &str) -> Result<EmailTemplateRow> {
        let conn = self.conn.lock().unwrap();
        let lang = db_language(&conn);
        let row: rusqlite::Result<(String, String, String, String)> = conn.query_row(
            "SELECT subject, html_body, text_body, updated_at FROM email_templates WHERE key = ?1",
            params![key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        );
        match row {
            Ok((subject, html_body, text_body, updated_at)) => Ok(EmailTemplateRow {
                key: key.to_string(),
                subject,
                html_body,
                text_body,
                updated_at,
            }),
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                let (subject, html_body, text_body) = default_email_template(key, &lang);
                Ok(EmailTemplateRow {
                    key: key.to_string(),
                    subject,
                    html_body,
                    text_body,
                    updated_at: String::new(),
                })
            }
            Err(e) => Err(e),
        }
    }

    pub fn list_email_templates(&self) -> Result<Vec<EmailTemplateRow>> {
        let mut out = Vec::with_capacity(TEMPLATE_KEYS.len());
        for &key in TEMPLATE_KEYS {
            out.push(self.get_email_template(key)?);
        }
        Ok(out)
    }

    pub fn save_email_template(
        &self,
        actor_id: i64,
        key: &str,
        subject: &str,
        html_body: &str,
        text_body: &str,
    ) -> Result<bool> {
        if !is_valid_template_key(key) {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO email_templates (key, subject, html_body, text_body, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(key) DO UPDATE SET
                subject = excluded.subject,
                html_body = excluded.html_body,
                text_body = excluded.text_body,
                updated_at = excluded.updated_at",
            params![key, subject.trim(), html_body, text_body, now],
        )?;
        record_audit_log(
            &conn,
            actor_id,
            "update_email_template",
            "email_template",
            0,
            key,
        )?;
        Ok(true)
    }

    pub fn reset_email_template(&self, actor_id: i64, key: &str) -> Result<bool> {
        if !is_valid_template_key(key) {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM email_templates WHERE key = ?1", params![key])?;
        record_audit_log(
            &conn,
            actor_id,
            "reset_email_template",
            "email_template",
            0,
            key,
        )?;
        Ok(true)
    }

    pub fn record_mail_log(
        &self,
        template_key: &str,
        recipient: &str,
        provider: &str,
        status: &str,
        error_message: &str,
    ) {
        if let Ok(conn) = self.conn.lock() {
            let trimmed_err: String = error_message.chars().take(400).collect();
            let _ = conn.execute(
                "INSERT INTO mail_logs (template_key, recipient, provider, status, error_message, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    template_key,
                    recipient.trim(),
                    provider,
                    status,
                    trimmed_err,
                    Utc::now().to_rfc3339()
                ],
            );
            let _ = conn.execute(
                "DELETE FROM mail_logs WHERE id NOT IN (SELECT id FROM mail_logs ORDER BY id DESC LIMIT 100)",
                [],
            );
        }
    }

    pub fn list_recent_mail_logs(&self, limit: usize) -> Result<Vec<MailLogEntry>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT id, template_key, recipient, provider, status, error_message, created_at
             FROM mail_logs
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let created_raw: String = r.get(6)?;
            Ok(MailLogEntry {
                id: r.get(0)?,
                template_key: r.get(1)?,
                recipient: r.get(2)?,
                provider: r.get(3)?,
                status: r.get(4)?,
                error_message: r.get(5)?,
                created_ago: format_relative_time(&created_raw, &language),
            })
        })?;
        rows.collect()
    }

    pub fn find_user_for_password_reset(
        &self,
        email: &str,
    ) -> Result<Option<(i64, String, String, bool)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, String, i64)> = conn.query_row(
            "SELECT id, username, COALESCE(email, ''), COALESCE(is_banned, 0)
             FROM users
             WHERE email = ?1 COLLATE NOCASE AND password_hash IS NOT NULL",
            params![email.trim()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        );
        match row {
            Ok((id, uname, em, banned)) => Ok(Some((id, uname, em, banned == 1))),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn user_email_and_name(&self, user_id: i64) -> Result<Option<(String, String, bool)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, String, Option<String>)> = conn.query_row(
            "SELECT username, COALESCE(email, ''), email_verified_at FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        match row {
            Ok((uname, email, verified)) => Ok(Some((
                uname,
                email,
                verified.as_deref().is_some_and(|s| !s.is_empty()),
            ))),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn is_user_email_verified(&self, user_id: i64) -> Result<bool> {
        Ok(self
            .user_email_and_name(user_id)?
            .is_some_and(|(_, _, verified)| verified))
    }

    pub fn create_auth_token(
        &self,
        user_id: i64,
        purpose: &str,
        ttl_minutes: i64,
    ) -> Result<String> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let expires_str = (now + Duration::minutes(ttl_minutes.max(5))).to_rfc3339();
        let _ = conn.execute(
            "DELETE FROM auth_tokens WHERE expires_at <= ?1 OR (user_id = ?2 AND purpose = ?3 AND used_at IS NULL)",
            params![now_str, user_id, purpose],
        );
        let raw_token = crate::security::generate_token();
        let token_hash = hash_token(&raw_token);
        conn.execute(
            "INSERT INTO auth_tokens (user_id, purpose, token_hash, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user_id, purpose, token_hash, expires_str, now_str],
        )?;
        Ok(raw_token)
    }

    pub fn peek_valid_auth_token(
        &self,
        raw_token: &str,
        purpose: &str,
    ) -> Result<Option<(i64, String, String)>> {
        if raw_token.len() < 32 {
            return Ok(None);
        }
        let conn = self.conn.lock().unwrap();
        let token_hash = hash_token(raw_token);
        let now = Utc::now().to_rfc3339();
        let row: rusqlite::Result<(i64, String, String)> = conn.query_row(
            "SELECT u.id, u.username, COALESCE(u.email, '')
             FROM auth_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1 AND t.purpose = ?2 AND t.used_at IS NULL AND t.expires_at > ?3 AND COALESCE(u.is_banned, 0) = 0",
            params![token_hash, purpose, now],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        match row {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn consume_password_reset_token(
        &self,
        raw_token: &str,
        new_password: &str,
    ) -> Result<Option<String>> {
        if raw_token.len() < 32 {
            return Ok(None);
        }
        let conn = self.conn.lock().unwrap();
        let token_hash = hash_token(raw_token);
        let now = Utc::now().to_rfc3339();
        let row: rusqlite::Result<(i64, i64, String)> = conn.query_row(
            "SELECT t.id, u.id, u.username
             FROM auth_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1 AND t.purpose = 'password_reset' AND t.used_at IS NULL AND t.expires_at > ?2 AND COALESCE(u.is_banned, 0) = 0",
            params![token_hash, now],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (token_id, user_id, username) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let new_hash = Argon2::default()
            .hash_password(new_password.as_bytes())
            .map_err(|_| rusqlite::Error::InvalidParameterName("password hashing failed".into()))?
            .to_string();
        conn.execute(
            "UPDATE auth_tokens SET used_at = ?1 WHERE id = ?2",
            params![now, token_id],
        )?;
        conn.execute(
            "UPDATE users SET password_hash = ?1, email_verified_at = COALESCE(email_verified_at, ?2) WHERE id = ?3",
            params![new_hash, now, user_id],
        )?;
        let _ = conn.execute(
            "UPDATE forum_admins SET password_hash = ?1 WHERE user_id = ?2",
            params![new_hash, user_id],
        );
        conn.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![user_id],
        )?;
        let _ = conn.execute(
            "DELETE FROM admin_sessions WHERE admin_id IN (SELECT id FROM forum_admins WHERE user_id = ?1)",
            params![user_id],
        );
        Ok(Some(username))
    }

    pub fn consume_email_verification_token(&self, raw_token: &str) -> Result<Option<String>> {
        if raw_token.len() < 32 {
            return Ok(None);
        }
        let conn = self.conn.lock().unwrap();
        let token_hash = hash_token(raw_token);
        let now = Utc::now().to_rfc3339();
        let row: rusqlite::Result<(i64, i64, String)> = conn.query_row(
            "SELECT t.id, u.id, u.username
             FROM auth_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1 AND t.purpose = 'email_verify' AND t.used_at IS NULL AND t.expires_at > ?2",
            params![token_hash, now],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (token_id, user_id, username) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        conn.execute(
            "UPDATE auth_tokens SET used_at = ?1 WHERE id = ?2",
            params![now, token_id],
        )?;
        conn.execute(
            "UPDATE users SET email_verified_at = ?1 WHERE id = ?2",
            params![now, user_id],
        )?;
        Ok(Some(username))
    }
}

fn filter_visible_nodes(all: &[Category], actor: Actor) -> Vec<Category> {
    let by_id: std::collections::HashMap<i64, &Category> = all.iter().map(|c| (c.id, c)).collect();
    let mut visible = Vec::new();
    for node in all {
        if !actor.can_view_access(&node.view_access) {
            continue;
        }
        let mut allowed = true;
        let mut cur_parent = node.parent_id;
        for _ in 0..32 {
            let Some(pid) = cur_parent else { break };
            let Some(parent) = by_id.get(&pid) else {
                break;
            };
            if !actor.can_view_access(&parent.view_access) {
                allowed = false;
                break;
            }
            cur_parent = parent.parent_id;
        }
        if allowed {
            visible.push(node.clone());
        }
    }
    visible
}

fn rank_trending_threads(all: Vec<ThreadSummary>) -> Vec<ThreadSummary> {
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

    feed
}

fn is_descendant_of(conn: &Connection, candidate_parent: i64, node_id: i64) -> Result<bool> {
    let mut cur = Some(candidate_parent);
    for _ in 0..32 {
        let Some(id) = cur else {
            return Ok(false);
        };
        if id == node_id {
            return Ok(true);
        }
        cur = conn
            .query_row(
                "SELECT parent_id FROM categories WHERE id = ?1",
                params![id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten();
    }
    Ok(false)
}

fn build_depth_first_tree(flat: Vec<Category>) -> Vec<Category> {
    let mut subforum_map: std::collections::HashMap<i64, Vec<SubforumLink>> =
        std::collections::HashMap::new();
    for item in &flat {
        if let Some(pid) = item.parent_id {
            if item.display_in_list && !item.is_category() {
                subforum_map.entry(pid).or_default().push(SubforumLink {
                    id: item.id,
                    name: item.name.clone(),
                    url: item.url(),
                    is_link: item.is_link(),
                });
            }
        }
    }

    let mut children_map: std::collections::HashMap<Option<i64>, Vec<Category>> =
        std::collections::HashMap::new();
    for mut item in flat {
        if let Some(subs) = subforum_map.remove(&item.id) {
            item.subforums = subs;
        }
        children_map.entry(item.parent_id).or_default().push(item);
    }

    fn walk(
        parent: Option<i64>,
        depth: usize,
        map: &mut std::collections::HashMap<Option<i64>, Vec<Category>>,
        visited: &mut HashSet<i64>,
        out: &mut Vec<Category>,
    ) {
        if let Some(nodes) = map.remove(&parent) {
            for mut node in nodes {
                if !visited.insert(node.id) {
                    continue;
                }
                node.depth = depth;
                let id = node.id;
                out.push(node);
                walk(Some(id), depth + 1, map, visited, out);
            }
        }
    }

    let mut out = Vec::new();
    let mut visited = HashSet::new();
    walk(None, 0, &mut children_map, &mut visited, &mut out);
    // Append any remaining detached nodes safely
    let remaining_keys: Vec<Option<i64>> = children_map.keys().copied().collect();
    for key in remaining_keys {
        walk(key, 0, &mut children_map, &mut visited, &mut out);
    }
    out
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
        (4, "hierarchical_node_tree"),
        (5, "user_profile_avatar_and_account_settings"),
        (6, "mail_system_tokens_and_node_permissions"),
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
            },
        )
        .unwrap();
        let mg = db.mail_settings();
        assert_eq!(mg.provider, "mailgun");
        assert_eq!(mg.api_key, "key-mailgun-secret");
        assert!(mg.saved_api_providers.contains(&"resend".to_string()));
        assert!(mg.saved_api_providers.contains(&"mailgun".to_string()));

        // Custom HTML email template save & reset
        assert_eq!(db.list_email_templates().unwrap().len(), 4);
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
            is_banned: false,
        };
        let admin = Actor {
            user_id: Some(1),
            is_admin: true,
            is_moderator: false,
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
}
