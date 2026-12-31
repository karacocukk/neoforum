use super::{
    db_language, record_audit_log, split_thread_tags, Db, ProfileUpdate, SessionContext,
    UserProfileBundle,
};
use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension, Result, TransactionBehavior};
use std::sync::OnceLock;

use crate::i18n::{format_joined_date, format_relative_time};
use crate::markdown::plain_snippet;
use crate::models::{ProfilePostSummary, ThreadSummary, UserProfile};
use crate::permissions::Actor;

fn dummy_argon2_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        Argon2::default()
            .hash_password(b"neoforum-dummy-timing-shield-2026")
            .expect("argon2 dummy hash")
            .to_string()
    })
}

fn verify_argon2_password(hash: &str, candidate: &str) -> bool {
    PasswordHash::new(hash).ok().is_some_and(|parsed| {
        Argon2::default()
            .verify_password(candidate.as_bytes(), &parsed)
            .is_ok()
    })
}

impl Db {
    pub fn actor_for_user(&self, user_id: i64) -> Result<Actor> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(bool, bool, bool)> = conn
            .query_row(
                "SELECT COALESCE(is_admin, 0), COALESCE(is_moderator, 0), COALESCE(is_banned, 0)
                 FROM users WHERE id = ?1",
                params![user_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)? == 1,
                        r.get::<_, i64>(1)? == 1,
                        r.get::<_, i64>(2)? == 1,
                    ))
                },
            )
            .optional()?;
        let Some((is_admin, is_moderator, is_banned)) = row else {
            return Ok(Actor::default());
        };
        let is_forum_moderator: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM forum_moderators WHERE user_id = ?1)",
            params![user_id],
            |r| r.get(0),
        )?;
        Ok(Actor {
            user_id: Some(user_id),
            is_admin,
            is_moderator,
            is_forum_moderator,
            is_banned,
        })
    }

    pub fn update_username(&self, user_id: i64, username: &str) -> Result<bool> {
        let name = username.trim();
        if !crate::security::is_valid_username(name) {
            return Ok(false);
        }
        let conn = self.conn.lock().unwrap();
        let duplicate: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE username=?1 COLLATE NOCASE AND id<>?2)",
            params![name, user_id],
            |r| r.get(0),
        )?;
        if duplicate {
            return Ok(false);
        }
        conn.execute(
            "UPDATE users SET username=?1 WHERE id=?2",
            params![name, user_id],
        )?;
        Ok(true)
    }

    pub fn delete_user_account(
        &self,
        user_id: i64,
        current_password: &str,
    ) -> Result<AccountDeletionResult> {
        let (hash, is_admin): (Option<String>, bool) = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT password_hash, is_admin FROM users WHERE id=?1",
                params![user_id],
                |r| Ok((r.get(0)?, r.get::<_, i64>(1)? == 1)),
            )?
        };
        let Some(hash) = hash else {
            return Ok(AccountDeletionResult::InvalidPassword);
        };
        if !verify_argon2_password(&hash, current_password) {
            return Ok(AccountDeletionResult::InvalidPassword);
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if is_admin {
            let admin_count: i64 =
                tx.query_row("SELECT COUNT(*) FROM users WHERE is_admin=1", [], |r| {
                    r.get(0)
                })?;
            if admin_count <= 1 {
                return Ok(AccountDeletionResult::LastAdmin);
            }
        }
        let replacement = format!("deleted-user-{user_id}");
        tx.execute(
            "UPDATE users SET username=?1, email=NULL, password_hash=NULL, is_admin=0, is_moderator=0,
             is_banned=1, initials='DU', avatar_color='#777777', role_label='Deleted member', signature=NULL,
             bio='', location='', website='', avatar_url='', email_unsub_token='', email_verified_at=NULL WHERE id=?2",
            params![replacement,user_id],
        )?;
        tx.execute(
            "DELETE FROM user_sessions WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute("DELETE FROM auth_tokens WHERE user_id=?1", params![user_id])?;
        tx.execute(
            "DELETE FROM thread_follows WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute(
            "DELETE FROM post_bookmarks WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute(
            "DELETE FROM user_notifications WHERE user_id=?1 OR actor_id=?1",
            params![user_id],
        )?;
        tx.execute("DELETE FROM user_drafts WHERE user_id=?1", params![user_id])?;
        tx.execute(
            "DELETE FROM forum_moderators WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute("DELETE FROM user_mutes WHERE user_id=?1", params![user_id])?;
        tx.execute(
            "DELETE FROM thread_read_state WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute(
            "DELETE FROM forum_read_state WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute("UPDATE post_reactions SET count=MAX(0,count-(SELECT COUNT(*) FROM post_user_reactions r WHERE r.post_id=post_reactions.post_id AND r.kind=post_reactions.kind AND r.user_id=?1))", params![user_id])?;
        tx.execute("DELETE FROM post_reactions WHERE count=0", [])?;
        tx.execute("UPDATE threads SET reaction_count=MAX(0,reaction_count-(SELECT COUNT(*) FROM post_user_reactions r JOIN posts p ON p.id=r.post_id WHERE p.thread_id=threads.id AND r.user_id=?1))", params![user_id])?;
        tx.execute(
            "DELETE FROM post_user_reactions WHERE user_id=?1",
            params![user_id],
        )?;
        tx.execute(
            "DELETE FROM post_reports WHERE reporter_id=?1",
            params![user_id],
        )?;
        tx.commit()?;
        Ok(AccountDeletionResult::Deleted)
    }

    pub fn export_user_data(&self, user_id: i64) -> Result<serde_json::Value> {
        let actor = self.actor_for_user(user_id)?;
        self.export_user_data_for(user_id, actor)
    }

    pub fn export_user_data_for(&self, user_id: i64, actor: Actor) -> Result<serde_json::Value> {
        let visible_cats = self.visible_category_ids_for(actor)?;
        let can_see_hidden = actor.can_moderate();
        let conn = self.conn.lock().unwrap();
        let profile = conn.query_row(
            "SELECT username, email, COALESCE(bio,''), COALESCE(location,''), COALESCE(website,''), COALESCE(signature,''), created_at FROM users WHERE id=?1",
            params![user_id],
            |r| Ok(serde_json::json!({"username":r.get::<_,String>(0)?, "email":r.get::<_,String>(1)?, "bio":r.get::<_,String>(2)?, "location":r.get::<_,String>(3)?, "website":r.get::<_,String>(4)?, "signature":r.get::<_,String>(5)?, "created_at":r.get::<_,String>(6)?})),
        )?;
        let mut stmt = conn.prepare("SELECT p.id, p.thread_id, t.title, p.post_number, p.body_md, p.created_at, t.category_id, COALESCE(p.is_hidden, 0) FROM posts p JOIN threads t ON t.id=p.thread_id WHERE p.author_id=?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL ORDER BY p.id")?;
        let posts: Vec<serde_json::Value> = stmt
            .query_map(params![user_id], |r| {
                let cat_id: i64 = r.get(6)?;
                let is_hidden = r.get::<_, i64>(7)? == 1;
                Ok((
                    cat_id,
                    is_hidden,
                    serde_json::json!({"id":r.get::<_,i64>(0)?, "thread_id":r.get::<_,i64>(1)?, "thread_title":r.get::<_,String>(2)?, "post_number":r.get::<_,i64>(3)?, "body_markdown":r.get::<_,String>(4)?, "created_at":r.get::<_,String>(5)?}),
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, is_hidden, _)| {
                visible_cats.contains(cat_id) && (can_see_hidden || !is_hidden)
            })
            .map(|(_, _, val)| val)
            .collect();
        let mut stmt = conn.prepare("SELECT b.post_id, p.thread_id, t.title, p.body_md, b.created_at, t.category_id, COALESCE(p.is_hidden, 0) FROM post_bookmarks b JOIN posts p ON p.id=b.post_id JOIN threads t ON t.id=p.thread_id WHERE b.user_id=?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL ORDER BY b.created_at DESC")?;
        let bookmarks: Vec<serde_json::Value> = stmt
            .query_map(params![user_id], |r| {
                let cat_id: i64 = r.get(5)?;
                let is_hidden = r.get::<_, i64>(6)? == 1;
                Ok((
                    cat_id,
                    is_hidden,
                    serde_json::json!({"post_id":r.get::<_,i64>(0)?, "thread_id":r.get::<_,i64>(1)?, "thread_title":r.get::<_,String>(2)?, "body_markdown":r.get::<_,String>(3)?, "created_at":r.get::<_,String>(4)?}),
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, is_hidden, _)| {
                visible_cats.contains(cat_id) && (can_see_hidden || !is_hidden)
            })
            .map(|(_, _, val)| val)
            .collect();
        let mut stmt = conn.prepare("SELECT post_id, kind, created_at FROM post_user_reactions WHERE user_id=?1 ORDER BY created_at")?;
        let reactions = stmt.query_map(params![user_id], |r| Ok(serde_json::json!({"post_id":r.get::<_,i64>(0)?, "kind":r.get::<_,String>(1)?, "created_at":r.get::<_,String>(2)?})))?.collect::<Result<Vec<_>>>()?;
        let mut stmt = conn.prepare("SELECT f.thread_id, t.title, f.created_at, t.category_id FROM thread_follows f JOIN threads t ON t.id=f.thread_id WHERE f.user_id=?1 AND t.deleted_at IS NULL ORDER BY f.created_at")?;
        let follows: Vec<serde_json::Value> = stmt
            .query_map(params![user_id], |r| {
                let cat_id: i64 = r.get(3)?;
                Ok((
                    cat_id,
                    serde_json::json!({"thread_id":r.get::<_,i64>(0)?, "thread_title":r.get::<_,String>(1)?, "created_at":r.get::<_,String>(2)?}),
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, _)| visible_cats.contains(cat_id))
            .map(|(_, val)| val)
            .collect();
        let mut stmt = conn.prepare("SELECT id, kind, actor_id, post_id, thread_id, created_at, read_at FROM user_notifications WHERE user_id=?1 ORDER BY id")?;
        let notifications = stmt.query_map(params![user_id], |r| Ok(serde_json::json!({"id":r.get::<_,i64>(0)?, "kind":r.get::<_,String>(1)?, "actor_id":r.get::<_,i64>(2)?, "post_id":r.get::<_,i64>(3)?, "thread_id":r.get::<_,i64>(4)?, "created_at":r.get::<_,String>(5)?, "read_at":r.get::<_,Option<String>>(6)?})))?.collect::<Result<Vec<_>>>()?;
        Ok(
            serde_json::json!({"profile":profile,"posts":posts,"bookmarks":bookmarks,"reactions":reactions,"followed_threads":follows,"notifications":notifications}),
        )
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
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let admin_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| {
                r.get(0)
            })?;
        if admin_count > 0 {
            return Ok(false);
        }
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE username = ?1 COLLATE NOCASE)",
            params![name],
            |r| r.get(0),
        )?;
        if duplicate {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE),
                Some("UNIQUE constraint failed: users.username".into()),
            ));
        }
        tx.execute(
            "INSERT INTO users (username, email, password_hash, is_admin, initials, avatar_color, role_label, post_count, created_at, email_verified_at) VALUES (?1, ?2, ?3, 1, ?4, ?5, 'Administrator', 0, ?6, ?6)",
            params![name, email.trim(), password_hash, initials, color, now],
        )?;
        tx.commit()?;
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
        let duplicate: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE username = ?1 COLLATE NOCASE)",
            params![name],
            |r| r.get(0),
        )?;
        if duplicate {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE),
                Some("UNIQUE constraint failed: users.username".into()),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let verified_at: Option<&str> = if is_admin { Some(&now) } else { None };
        conn.execute(
            "INSERT INTO users (username, email, password_hash, is_admin, initials, avatar_color, role_label, post_count, created_at, email_verified_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
            params![name, email.trim(), password_hash, is_admin as i64, initials, color, if is_admin { "Administrator" } else { "Member" }, now, verified_at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn login_user(&self, login: &str, password: &str) -> Result<Option<String>> {
        self.login_user_with_persistence(login, password, true)
    }

    pub fn login_user_with_persistence(
        &self,
        login: &str,
        password: &str,
        remember_me: bool,
    ) -> Result<Option<String>> {
        let row: Option<(i64, String, i64)> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT id, password_hash, COALESCE(is_banned, 0) FROM users WHERE (username = ?1 COLLATE NOCASE OR email = ?1 COLLATE NOCASE) AND password_hash IS NOT NULL",
                params![login.trim()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
        };
        let Some((user_id, hash, is_banned)) = row else {
            let _ = verify_argon2_password(dummy_argon2_hash(), password);
            return Ok(None);
        };
        if is_banned == 1 {
            let _ = verify_argon2_password(dummy_argon2_hash(), password);
            return Ok(None);
        }
        if !verify_argon2_password(&hash, password) {
            return Ok(None);
        }
        let conn = self.conn.lock().unwrap();
        let now = Utc::now();
        let _ = conn.execute(
            "DELETE FROM user_sessions WHERE expires_at <= ?1",
            params![now.to_rfc3339()],
        );
        let token = crate::security::generate_token();
        let csrf = crate::security::generate_token();
        let expires = (now + Duration::days(if remember_me { 14 } else { 1 })).to_rfc3339();
        conn.execute("INSERT INTO user_sessions (token, user_id, csrf_token, expires_at) VALUES (?1, ?2, ?3, ?4)", params![token, user_id, csrf, expires])?;
        Ok(Some(token))
    }

    pub fn session_context(&self, token: &str) -> Result<Option<SessionContext>> {
        let conn = self.conn.lock().unwrap();
        let result = conn.query_row(
            "SELECT u.id, u.username, COALESCE(u.avatar_url, ''), u.is_admin, COALESCE(u.is_moderator, 0), COALESCE(u.is_banned, 0), s.csrf_token,
                    EXISTS(SELECT 1 FROM forum_moderators fm WHERE fm.user_id = u.id) AS is_forum_moderator
             FROM user_sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token = ?1 AND s.expires_at > ?2 AND COALESCE(u.is_banned, 0) = 0",
            params![token, Utc::now().to_rfc3339()],
            |r| {
                Ok(SessionContext {
                    user_id: r.get(0)?,
                    username: r.get(1)?,
                    avatar_url: r.get(2)?,
                    is_admin: r.get::<_, i64>(3)? == 1,
                    is_moderator: r.get::<_, i64>(4)? == 1,
                    is_banned: r.get::<_, i64>(5)? == 1,
                    csrf_token: r.get(6)?,
                    is_forum_moderator: r.get::<_, i64>(7)? == 1,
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
    pub fn get_user_profile(&self, username: &str) -> Result<Option<UserProfileBundle>> {
        self.get_user_profile_for(
            username,
            Actor {
                user_id: Some(1),
                is_admin: true,
                is_moderator: false,
                is_forum_moderator: false,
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
            email_followed_replies: bool,
            signature: Option<String>,
            joined_raw: String,
            post_count: i64,
        }
        let row: rusqlite::Result<RawProfileRow> = conn.query_row(
            "SELECT id, username, COALESCE(email, ''), initials, avatar_color,
                    COALESCE(avatar_url, ''), COALESCE(bio, ''), COALESCE(location, ''), COALESCE(website, ''),
                    role_label, is_admin, COALESCE(is_moderator, 0), COALESCE(is_banned, 0),
                    email_verified_at, COALESCE(email_followed_replies, 1), signature, created_at, post_count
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
                    email_followed_replies: r.get::<_, i64>(14)? != 0,
                    signature: r.get(15)?,
                    joined_raw: r.get(16)?,
                    post_count: r.get(17)?,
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
            email_followed_replies,
            signature,
            joined_raw,
            post_count,
        } = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };

        let thread_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE author_id = ?1 AND deleted_at IS NULL AND pending_approval = 0",
            params![id],
            |r| r.get(0),
        )?;
        let reaction_count: i64 = conn.query_row(
            "SELECT COALESCE(SUM(pr.count), 0)
             FROM post_reactions pr
             JOIN posts p ON p.id = pr.post_id
             JOIN threads t ON t.id = p.thread_id
             WHERE p.author_id = ?1 AND p.is_hidden = 0 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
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
                u.username, u.initials, u.avatar_color, COALESCE(u.avatar_url, ''),
                lp.username, lp.initials, lp.avatar_color, COALESCE(lp.avatar_url, ''),
                t.reply_count, t.view_count, t.reaction_count,
                t.created_at, t.last_post_at, t.is_pinned, t.is_locked, t.is_wiki,
                COALESCE((
                    SELECT GROUP_CONCAT(tag, char(31))
                    FROM (
                        SELECT tag FROM thread_tags
                        WHERE thread_id = t.id
                        ORDER BY created_at ASC, rowid ASC
                    )
                ), ''),
                t.accepted_post_id
             FROM threads t
             JOIN categories c ON t.category_id = c.id
             JOIN users u ON t.author_id = u.id
             JOIN users lp ON t.last_poster_id = lp.id
             WHERE t.author_id = ?1 AND t.deleted_at IS NULL AND t.pending_approval = 0
             ORDER BY t.created_at DESC
             LIMIT 30",
        )?;
        let threads: Vec<ThreadSummary> = t_stmt
            .query_map(params![id], |r| {
                let created_raw: String = r.get(21)?;
                let last_raw: String = r.get(22)?;
                Ok(ThreadSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    slug: r.get(2)?,
                    prefix: r.get(3)?,
                    prefix_color: r.get(4)?,
                    tags: split_thread_tags(&r.get::<_, String>(26)?),
                    category_id: r.get(5)?,
                    category_name: r.get(6)?,
                    category_slug: r.get(7)?,
                    category_icon: r.get(8)?,
                    category_color: r.get(9)?,
                    author_name: r.get(10)?,
                    author_initials: r.get(11)?,
                    author_color: r.get(12)?,
                    author_avatar_url: r.get(13)?,
                    last_poster_name: r.get(14)?,
                    last_poster_initials: r.get(15)?,
                    last_poster_color: r.get(16)?,
                    last_poster_avatar_url: r.get(17)?,
                    reply_count: r.get(18)?,
                    view_count: r.get(19)?,
                    reaction_count: r.get(20)?,
                    created_ago: format_relative_time(&created_raw, &language),
                    last_post_ago: format_relative_time(&last_raw, &language),
                    is_pinned: r.get::<_, i64>(23)? == 1,
                    is_locked: r.get::<_, i64>(24)? == 1,
                    is_wiki: r.get::<_, i64>(25)? == 1,
                    accepted_post_id: r.get(27)?,
                    needs_reply_slot: false,
                    is_unread: false,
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
             WHERE p.author_id = ?1 AND p.is_hidden = 0 AND p.deleted_at IS NULL AND t.deleted_at IS NULL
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
                email_followed_replies,
                signature,
                joined_at_raw: joined_raw.clone(),
                joined_display: format_joined_date(&joined_raw, &language),
                post_count,
                thread_count,
                reaction_count,
                active_sessions,
            },
            threads,
            recent_posts,
        )))
    }

    /// Counts non-hidden, non-deleted posts by `user_id` inside guest-visible categories.
    pub fn user_public_post_count(&self, user_id: i64) -> Result<i64> {
        let visible_cats = self.visible_category_ids_for(Actor::default())?;
        if visible_cats.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT t.category_id
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.author_id = ?1
               AND p.is_hidden = 0
               AND p.deleted_at IS NULL
               AND t.deleted_at IS NULL",
        )?;
        let count = stmt
            .query_map(params![user_id], |r| r.get::<_, i64>(0))?
            .filter_map(Result::ok)
            .filter(|cat_id| visible_cats.contains(cat_id))
            .count() as i64;
        Ok(count)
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
            is_forum_moderator: false,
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

    pub fn set_user_email_followed_replies(&self, user_id: i64, enabled: bool) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE users SET email_followed_replies = ?1 WHERE id = ?2",
            params![i64::from(enabled), user_id],
        )?;
        Ok(())
    }

    pub fn update_user_email(
        &self,
        user_id: i64,
        current_password: &str,
        new_email: &str,
    ) -> Result<std::result::Result<(), &'static str>> {
        let hash_opt: Option<String> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT password_hash FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )?
        };
        let Some(hash_str) = hash_opt else {
            return Ok(Err("wrong_password"));
        };
        if !verify_argon2_password(&hash_str, current_password) {
            return Ok(Err("wrong_password"));
        }
        let conn = self.conn.lock().unwrap();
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
        let hash_opt: Option<String> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT password_hash FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )?
        };
        let Some(hash_str) = hash_opt else {
            return Ok(Err("wrong_password"));
        };
        if !verify_argon2_password(&hash_str, current_password) {
            return Ok(Err("wrong_password"));
        }
        let new_hash = Argon2::default()
            .hash_password(new_password.as_bytes())
            .map_err(|_| rusqlite::Error::InvalidParameterName("password hashing failed".into()))?
            .to_string();
        let conn = self.conn.lock().unwrap();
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
}

pub enum AccountDeletionResult {
    Deleted,
    InvalidPassword,
    LastAdmin,
}
