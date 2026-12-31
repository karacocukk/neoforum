use super::{db_language, record_audit_log, Db};
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::HashSet;

use crate::i18n::{format_joined_date, format_relative_time};
use crate::markdown::plain_snippet;
use crate::models::{
    AdminDashboardMetrics, AdminMemberRow, AuditLogEntry, ForumModeratorTarget, PendingPostItem,
    ReportItem, TrashedPostItem, TrashedThreadItem,
};

fn category_scope_clause(scope: Option<&[i64]>) -> String {
    match scope {
        None => String::new(),
        Some([]) => " AND 1 = 0".to_string(),
        Some(ids) => format!(
            " AND t.category_id IN ({})",
            ids.iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn recompute_user_post_counts(conn: &Connection, author_ids: &[i64]) -> Result<()> {
    let mut seen = HashSet::new();
    for &uid in author_ids {
        if !seen.insert(uid) {
            continue;
        }
        let count: i64 = conn.query_row(
            "SELECT COUNT(*)
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.author_id = ?1
               AND p.deleted_at IS NULL
               AND t.deleted_at IS NULL
               AND p.pending_approval = 0
               AND t.pending_approval = 0",
            params![uid],
            |r| r.get(0),
        )?;
        conn.execute(
            "UPDATE users SET post_count = ?1 WHERE id = ?2",
            params![count, uid],
        )?;
    }
    Ok(())
}

fn recompute_thread_and_fts(conn: &Connection, thread_id: i64) -> Result<()> {
    let row: Option<(String, Option<String>, i64)> = conn
        .query_row(
            "SELECT title, deleted_at, COALESCE(pending_approval, 0) FROM threads WHERE id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    conn.execute(
        "DELETE FROM threads_fts WHERE thread_id = ?1",
        params![thread_id],
    )?;
    let Some((title, deleted_at, thread_pending)) = row else {
        return Ok(());
    };
    let last_post: Option<(String, i64)> = conn
        .query_row(
            "SELECT created_at, author_id
             FROM posts
             WHERE thread_id = ?1 AND deleted_at IS NULL AND pending_approval = 0
             ORDER BY post_number DESC
             LIMIT 1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let reply_count: i64 = conn.query_row(
        "SELECT MAX(0, COUNT(*) - 1)
         FROM posts
         WHERE thread_id = ?1 AND deleted_at IS NULL AND pending_approval = 0",
        params![thread_id],
        |r| r.get(0),
    )?;
    if let Some((last_at, last_poster)) = last_post {
        conn.execute(
            "UPDATE threads
             SET reply_count = ?1, last_post_at = ?2, last_poster_id = ?3
             WHERE id = ?4",
            params![reply_count, last_at, last_poster, thread_id],
        )?;
    } else {
        conn.execute(
            "UPDATE threads SET reply_count = ?1 WHERE id = ?2",
            params![reply_count, thread_id],
        )?;
    }
    if deleted_at.is_none() && thread_pending == 0 {
        let mut p_stmt = conn.prepare(
            "SELECT body_md FROM posts WHERE thread_id = ?1 AND deleted_at IS NULL AND is_hidden = 0 AND pending_approval = 0",
        )?;
        let bodies: Vec<String> = p_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(p_stmt);
        for body in bodies {
            conn.execute(
                "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
                params![thread_id, title, body],
            )?;
        }
    }
    Ok(())
}

impl Db {
    pub fn move_thread(
        &self,
        thread_id: i64,
        target_category_id: i64,
        actor_id: i64,
    ) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let target_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM categories WHERE id=?1 AND node_type='forum')",
            params![target_category_id],
            |r| r.get(0),
        )?;
        if !target_exists {
            return Ok(false);
        }
        let changed = conn.execute(
            "UPDATE threads SET category_id=?1 WHERE id=?2",
            params![target_category_id, thread_id],
        )?;
        if changed > 0 {
            record_audit_log(
                &conn,
                actor_id,
                "move_thread",
                "thread",
                thread_id,
                &format!("Moved to forum {target_category_id}."),
            )?;
        }
        Ok(changed > 0)
    }

    pub fn mute_user(
        &self,
        user_id: i64,
        moderator_id: i64,
        days: i64,
        reason: &str,
    ) -> Result<bool> {
        let days = days.clamp(1, 30);
        let now = Utc::now();
        let expires = (now + chrono::Duration::days(days)).to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1 AND is_admin=0)",
            params![user_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Ok(false);
        }
        conn.execute("INSERT INTO user_mutes(user_id,moderator_id,reason,created_at,expires_at) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(user_id) DO UPDATE SET moderator_id=excluded.moderator_id,reason=excluded.reason,created_at=excluded.created_at,expires_at=excluded.expires_at", params![user_id,moderator_id,reason.trim().chars().take(300).collect::<String>(),now.to_rfc3339(),expires])?;
        record_audit_log(
            &conn,
            moderator_id,
            "mute_user",
            "user",
            user_id,
            &format!(
                "Temporary posting mute for {days} day(s). {}",
                reason.trim()
            ),
        )?;
        Ok(true)
    }

    pub fn unmute_user(&self, user_id: i64, moderator_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let changed = conn.execute("DELETE FROM user_mutes WHERE user_id=?1", params![user_id])?;
        if changed > 0 {
            record_audit_log(
                &conn,
                moderator_id,
                "unmute_user",
                "user",
                user_id,
                "Temporary posting mute removed.",
            )?;
        }
        Ok(changed > 0)
    }

    pub fn warn_user(&self, user_id: i64, moderator_id: i64, reason: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
            params![user_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Ok(false);
        }
        record_audit_log(
            &conn,
            moderator_id,
            "warn_user",
            "user",
            user_id,
            &reason.trim().chars().take(500).collect::<String>(),
        )?;
        Ok(true)
    }

    pub fn set_post_hidden(&self, post_id: i64, actor_id: i64, hidden: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let thread_info: Option<(i64, String, Option<String>)> = conn
            .query_row(
                "SELECT t.id, t.title, t.deleted_at
                 FROM posts p JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let changed = conn.execute(
            "UPDATE posts SET is_hidden=?1 WHERE id=?2",
            params![hidden as i64, post_id],
        )?;
        if changed > 0 {
            if let Some((thread_id, title, deleted_at)) = thread_info {
                if hidden {
                    conn.execute(
                        "UPDATE threads SET accepted_post_id = NULL WHERE id = ?1 AND accepted_post_id = ?2",
                        params![thread_id, post_id],
                    )?;
                }
                conn.execute(
                    "DELETE FROM threads_fts WHERE thread_id = ?1",
                    params![thread_id],
                )?;
                if deleted_at.is_none() {
                    let mut p_stmt = conn.prepare(
                        "SELECT body_md FROM posts WHERE thread_id = ?1 AND deleted_at IS NULL AND is_hidden = 0",
                    )?;
                    let bodies: Vec<String> = p_stmt
                        .query_map(params![thread_id], |r| r.get(0))?
                        .collect::<Result<Vec<_>>>()?;
                    drop(p_stmt);
                    for body in bodies {
                        conn.execute(
                            "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
                            params![thread_id, title, body],
                        )?;
                    }
                }
            }
            record_audit_log(
                &conn,
                actor_id,
                if hidden { "hide_post" } else { "restore_post" },
                "post",
                post_id,
                if hidden {
                    "Post hidden from members."
                } else {
                    "Post restored."
                },
            )?;
        }
        Ok(changed > 0)
    }

    pub fn set_thread_prefix(
        &self,
        thread_id: i64,
        prefix: Option<&str>,
        prefix_color: &str,
        actor_id: i64,
    ) -> Result<Option<(String, String)>> {
        let prefix = prefix.map(str::trim).filter(|value| !value.is_empty());
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(String, String)> = conn.query_row(
            "SELECT slug, title FROM threads WHERE id = ?1 AND deleted_at IS NULL",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        let (slug, title) = match row {
            Ok(value) => value,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(error) => return Err(error),
        };
        conn.execute(
            "UPDATE threads SET prefix = ?1, prefix_color = ?2 WHERE id = ?3",
            params![prefix, prefix_color, thread_id],
        )?;
        let (action, detail) = match prefix {
            Some(value) => ("set_thread_prefix", format!("Prefix set to {value}.")),
            None => ("clear_thread_prefix", "Prefix cleared.".to_string()),
        };
        record_audit_log(
            &conn,
            actor_id,
            action,
            "thread",
            thread_id,
            &format!("{title} — {detail}"),
        )?;
        Ok(Some((slug, title)))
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
            "SELECT c.id, c.slug, t.title
             FROM threads t JOIN categories c ON c.id = t.category_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (cat_id, cat_slug, title) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };

        let mut authors_stmt =
            conn.prepare("SELECT DISTINCT author_id FROM posts WHERE thread_id = ?1")?;
        let author_ids: Vec<i64> = authors_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(authors_stmt);

        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE threads SET deleted_at = ?1, deleted_by = ?2 WHERE id = ?3",
            params![now, actor_id, thread_id],
        )?;
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &author_ids)?;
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

    pub fn restore_thread(&self, thread_id: i64, actor_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT slug, title FROM threads WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![thread_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((slug, title)) = row else {
            return Ok(None);
        };

        let mut authors_stmt =
            conn.prepare("SELECT DISTINCT author_id FROM posts WHERE thread_id = ?1")?;
        let author_ids: Vec<i64> = authors_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(authors_stmt);

        conn.execute(
            "UPDATE threads SET deleted_at = NULL, deleted_by = NULL WHERE id = ?1",
            params![thread_id],
        )?;
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &author_ids)?;
        record_audit_log(
            &conn,
            actor_id,
            "restore_thread",
            "thread",
            thread_id,
            &title,
        )?;
        Ok(Some((thread_id, slug)))
    }

    pub fn purge_thread(&self, thread_id: i64, actor_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let title: Option<String> = conn
            .query_row(
                "SELECT title FROM threads WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![thread_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(title) = title else {
            return Ok(false);
        };

        let mut authors_stmt =
            conn.prepare("SELECT DISTINCT author_id FROM posts WHERE thread_id = ?1")?;
        let author_ids: Vec<i64> = authors_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(authors_stmt);

        conn.execute(
            "DELETE FROM threads_fts WHERE thread_id = ?1",
            params![thread_id],
        )?;
        conn.execute("DELETE FROM threads WHERE id = ?1", params![thread_id])?;
        recompute_user_post_counts(&conn, &author_ids)?;
        record_audit_log(&conn, actor_id, "purge_thread", "thread", thread_id, &title)?;
        Ok(true)
    }

    pub fn delete_post(&self, post_id: i64, actor_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, i64, i64)> = conn.query_row(
            "SELECT p.thread_id, t.slug, p.author_id, p.post_number
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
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

        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE posts SET deleted_at = ?1, deleted_by = ?2 WHERE id = ?3",
            params![now, actor_id, post_id],
        )?;
        conn.execute(
            "UPDATE threads SET accepted_post_id = NULL WHERE id = ?1 AND accepted_post_id = ?2",
            params![thread_id, post_id],
        )?;
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &[author_id])?;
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

    pub fn restore_post(&self, post_id: i64, actor_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(i64, String, i64, i64)> = conn
            .query_row(
                "SELECT p.thread_id, t.slug, p.author_id, p.post_number
                 FROM posts p JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1 AND p.deleted_at IS NOT NULL AND t.deleted_at IS NULL",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((thread_id, slug, author_id, post_number)) = row else {
            return Ok(None);
        };

        conn.execute(
            "UPDATE posts SET deleted_at = NULL, deleted_by = NULL WHERE id = ?1",
            params![post_id],
        )?;
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &[author_id])?;
        record_audit_log(
            &conn,
            actor_id,
            "restore_post",
            "post",
            post_id,
            &format!("thread #{thread_id} post #{post_number}"),
        )?;
        Ok(Some((thread_id, slug)))
    }

    pub fn purge_post(&self, post_id: i64, actor_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(i64, i64, i64)> = conn
            .query_row(
                "SELECT thread_id, author_id, post_number
                 FROM posts
                 WHERE id = ?1 AND post_number > 1 AND deleted_at IS NOT NULL",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((thread_id, author_id, post_number)) = row else {
            return Ok(false);
        };

        conn.execute(
            "UPDATE threads SET accepted_post_id = NULL WHERE id = ?1 AND accepted_post_id = ?2",
            params![thread_id, post_id],
        )?;
        conn.execute("DELETE FROM posts WHERE id = ?1", params![post_id])?;
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &[author_id])?;
        record_audit_log(
            &conn,
            actor_id,
            "purge_post",
            "post",
            post_id,
            &format!("thread #{thread_id} post #{post_number}"),
        )?;
        Ok(true)
    }

    pub fn list_trashed_threads(&self, limit: usize) -> Result<Vec<TrashedThreadItem>> {
        self.list_trashed_threads_scoped(limit, None)
    }

    pub fn list_trashed_threads_scoped(
        &self,
        limit: usize,
        scope: Option<&[i64]>,
    ) -> Result<Vec<TrashedThreadItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let scope_clause = category_scope_clause(scope);
        let sql = format!(
            "SELECT t.id, t.title, c.name, a.username, COALESCE(d.username, a.username), t.reply_count, t.deleted_at
             FROM threads t
             JOIN categories c ON c.id = t.category_id
             JOIN users a ON a.id = t.author_id
             LEFT JOIN users d ON d.id = t.deleted_by
             WHERE t.deleted_at IS NOT NULL{scope_clause}
             ORDER BY t.deleted_at DESC, t.id DESC
             LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let deleted_raw: String = r.get(6)?;
            Ok(TrashedThreadItem {
                id: r.get(0)?,
                title: r.get(1)?,
                category_name: r.get(2)?,
                author_name: r.get(3)?,
                deleted_by_name: r.get(4)?,
                reply_count: r.get(5)?,
                deleted_ago: format_relative_time(&deleted_raw, &language),
            })
        })?;
        rows.collect::<Result<Vec<_>>>()
    }

    pub fn list_trashed_posts(&self, limit: usize) -> Result<Vec<TrashedPostItem>> {
        self.list_trashed_posts_scoped(limit, None)
    }

    pub fn list_trashed_posts_scoped(
        &self,
        limit: usize,
        scope: Option<&[i64]>,
    ) -> Result<Vec<TrashedPostItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let scope_clause = category_scope_clause(scope);
        let sql = format!(
            "SELECT p.id, p.thread_id, t.title, (t.deleted_at IS NOT NULL), p.post_number,
                    a.username, COALESCE(d.username, a.username), p.body_md, p.deleted_at
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             JOIN users a ON a.id = p.author_id
             LEFT JOIN users d ON d.id = p.deleted_by
             WHERE p.deleted_at IS NOT NULL AND p.post_number > 1{scope_clause}
             ORDER BY p.deleted_at DESC, p.id DESC
             LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let body_md: String = r.get(7)?;
            let deleted_raw: String = r.get(8)?;
            Ok(TrashedPostItem {
                id: r.get(0)?,
                thread_id: r.get(1)?,
                thread_title: r.get(2)?,
                thread_deleted: r.get::<_, i64>(3)? != 0,
                post_number: r.get(4)?,
                author_name: r.get(5)?,
                deleted_by_name: r.get(6)?,
                snippet: plain_snippet(&body_md, 140),
                deleted_ago: format_relative_time(&deleted_raw, &language),
            })
        })?;
        rows.collect::<Result<Vec<_>>>()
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
            "moderation" => "WHERE m.action IN ('pin_thread','unpin_thread','lock_thread','unlock_thread','set_thread_prefix','clear_thread_prefix','move_thread','delete_thread','restore_thread','purge_thread','delete_post','restore_post','purge_post','edit_post','hide_post','restore_hidden_post','resolve_report','dismiss_report')",
            "members" => "WHERE m.action IN ('grant_moderator','revoke_moderator','update_forum_moderator_scopes','ban_user','unban_user','mute_user','unmute_user','warn_user','revoke_sessions')",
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

    pub fn toggle_post_report(&self, post_id: i64, reporter_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts WHERE id = ?1",
            params![post_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Ok(None);
        }
        let open_report: Option<i64> = conn
            .query_row(
                "SELECT id FROM post_reports WHERE post_id = ?1 AND reporter_id = ?2 AND status = 'open' ORDER BY id DESC LIMIT 1",
                params![post_id, reporter_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(report_id) = open_report {
            conn.execute(
                "UPDATE post_reports SET status = 'withdrawn' WHERE id = ?1",
                params![report_id],
            )?;
            Ok(Some(false))
        } else {
            conn.execute(
                "INSERT INTO post_reports (post_id, reporter_id, reason, status, created_at)
                 VALUES (?1, ?2, '', 'open', ?3)",
                params![post_id, reporter_id, Utc::now().to_rfc3339()],
            )?;
            Ok(Some(true))
        }
    }

    pub fn list_user_reported_post_ids(
        &self,
        reporter_id: i64,
        thread_id: i64,
    ) -> Result<HashSet<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT r.post_id FROM post_reports r
             JOIN posts p ON p.id = r.post_id
             WHERE r.reporter_id = ?1 AND p.thread_id = ?2 AND r.status = 'open'",
        )?;
        let ids = stmt
            .query_map(params![reporter_id, thread_id], |r| r.get(0))?
            .collect::<Result<HashSet<i64>>>()?;
        Ok(ids)
    }

    pub fn list_open_reports(&self, limit: usize) -> Result<Vec<ReportItem>> {
        self.list_reports_filtered("open", limit)
    }

    pub fn list_reports_filtered(&self, status: &str, limit: usize) -> Result<Vec<ReportItem>> {
        self.list_reports_filtered_scoped(status, limit, None)
    }

    pub fn list_reports_filtered_scoped(
        &self,
        status: &str,
        limit: usize,
        scope: Option<&[i64]>,
    ) -> Result<Vec<ReportItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let scope_clause = category_scope_clause(scope);
        let status_filter = match status {
            "resolved" => Some("resolved"),
            "dismissed" => Some("dismissed"),
            "all" => None,
            _ => Some("open"),
        };
        let mut out = Vec::new();
        if let Some(st) = status_filter {
            let sql = format!(
                "SELECT r.id, r.post_id, p.thread_id, t.title, pa.username, p.author_id, rep.username, p.body_md, r.status, r.created_at
                 FROM post_reports r
                 JOIN posts p ON p.id = r.post_id
                 JOIN threads t ON t.id = p.thread_id
                 JOIN users pa ON pa.id = p.author_id
                 JOIN users rep ON rep.id = r.reporter_id
                 WHERE r.status = ?1{scope_clause}
                 ORDER BY r.id DESC
                 LIMIT ?2"
            );
            let mut stmt = conn.prepare(&sql)?;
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
            let sql = format!(
                "SELECT r.id, r.post_id, p.thread_id, t.title, pa.username, p.author_id, rep.username, p.body_md, r.status, r.created_at
                 FROM post_reports r
                 JOIN posts p ON p.id = r.post_id
                 JOIN threads t ON t.id = p.thread_id
                 JOIN users pa ON pa.id = p.author_id
                 JOIN users rep ON rep.id = r.reporter_id
                 WHERE 1 = 1{scope_clause}
                 ORDER BY r.id DESC
                 LIMIT ?1"
            );
            let mut stmt = conn.prepare(&sql)?;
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

    pub fn count_open_reports_scoped(&self, scope: Option<&[i64]>) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let scope_clause = category_scope_clause(scope);
        let sql = format!(
            "SELECT COUNT(*)
             FROM post_reports r
             JOIN posts p ON p.id = r.post_id
             JOIN threads t ON t.id = p.thread_id
             WHERE r.status = 'open'{scope_clause}"
        );
        conn.query_row(&sql, [], |r| r.get(0))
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

    pub fn forum_moderator_category_ids(&self, user_id: i64) -> Result<Vec<i64>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT category_id FROM forum_moderators WHERE user_id = ?1 ORDER BY category_id",
        )?;
        let ids = stmt
            .query_map(params![user_id], |row| row.get(0))?
            .collect::<Result<Vec<i64>>>()?;
        Ok(ids)
    }

    pub fn forum_moderator_target(&self, user_id: i64) -> Result<Option<ForumModeratorTarget>> {
        let conn = self.conn.lock().unwrap();
        let target = conn
            .query_row(
                "SELECT id, username, initials, avatar_color, role_label, is_admin, COALESCE(is_moderator, 0), COALESCE(is_banned, 0)
                 FROM users WHERE id = ?1",
                params![user_id],
                |r| {
                    Ok(ForumModeratorTarget {
                        id: r.get(0)?,
                        username: r.get(1)?,
                        initials: r.get(2)?,
                        avatar_color: r.get(3)?,
                        role_label: r.get(4)?,
                        is_admin: r.get::<_, i64>(5)? == 1,
                        is_moderator: r.get::<_, i64>(6)? == 1,
                        is_banned: r.get::<_, i64>(7)? == 1,
                    })
                },
            )
            .optional()?;
        Ok(target)
    }

    pub fn user_moderates_category(&self, user_id: i64, category_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM forum_moderators
                WHERE user_id = ?1 AND category_id = ?2
             )",
            params![user_id, category_id],
            |row| row.get(0),
        )?;
        Ok(exists == 1)
    }

    pub fn user_moderates_thread(&self, user_id: i64, thread_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM forum_moderators fm
                JOIN threads t ON t.category_id = fm.category_id
                WHERE fm.user_id = ?1 AND t.id = ?2
             )",
            params![user_id, thread_id],
            |row| row.get(0),
        )?;
        Ok(exists == 1)
    }

    pub fn user_moderates_post(&self, user_id: i64, post_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM forum_moderators fm
                JOIN threads t ON t.category_id = fm.category_id
                JOIN posts p ON p.thread_id = t.id
                WHERE fm.user_id = ?1 AND p.id = ?2
             )",
            params![user_id, post_id],
            |row| row.get(0),
        )?;
        Ok(exists == 1)
    }

    pub fn user_moderates_report(&self, user_id: i64, report_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM forum_moderators fm
                JOIN threads t ON t.category_id = fm.category_id
                JOIN posts p ON p.thread_id = t.id
                JOIN post_reports r ON r.post_id = p.id
                WHERE fm.user_id = ?1 AND r.id = ?2
             )",
            params![user_id, report_id],
            |row| row.get(0),
        )?;
        Ok(exists == 1)
    }

    pub fn set_user_moderation_profile(
        &self,
        target_user_id: i64,
        actor_id: i64,
        make_global: bool,
        category_ids: &[i64],
    ) -> Result<Option<(String, usize)>> {
        let mut conn = self.conn.lock().unwrap();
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

        let mut unique = HashSet::new();
        let mut selected = Vec::new();
        if !make_global {
            for &category_id in category_ids {
                if !unique.insert(category_id) {
                    continue;
                }
                let name: Option<String> = conn
                    .query_row(
                        "SELECT name FROM categories WHERE id = ?1 AND node_type = 'forum'",
                        params![category_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(name) = name {
                    selected.push((category_id, name));
                }
            }
        }

        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE users SET is_moderator = ?1, role_label = ?2 WHERE id = ?3",
            params![
                if make_global { 1 } else { 0 },
                if make_global { "Moderator" } else { "Member" },
                target_user_id
            ],
        )?;
        tx.execute(
            "DELETE FROM forum_moderators WHERE user_id = ?1",
            params![target_user_id],
        )?;
        let now = Utc::now().to_rfc3339();
        for (category_id, _) in &selected {
            tx.execute(
                "INSERT INTO forum_moderators (user_id, category_id, created_by, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![target_user_id, category_id, actor_id, now],
            )?;
        }
        // Scope changes affect authorization immediately, so clear the target's sessions.
        tx.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![target_user_id],
        )?;
        let details = if make_global {
            "global moderator".to_string()
        } else if selected.is_empty() {
            "forums: none".to_string()
        } else {
            format!(
                "forums: {}",
                selected
                    .iter()
                    .map(|(_, name)| name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        record_audit_log(
            &tx,
            actor_id,
            "update_forum_moderator_scopes",
            "user",
            target_user_id,
            &details,
        )?;
        tx.commit()?;
        Ok(Some((username, selected.len())))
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

    pub fn count_pending_approvals_scoped(&self, scope: Option<&[i64]>) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let scope_clause = category_scope_clause(scope);
        let sql = format!(
            "SELECT COUNT(*)
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.pending_approval = 1
               AND p.deleted_at IS NULL
               AND t.deleted_at IS NULL{scope_clause}"
        );
        conn.query_row(&sql, [], |r| r.get(0))
    }

    pub fn list_pending_posts_scoped(
        &self,
        limit: usize,
        scope: Option<&[i64]>,
    ) -> Result<Vec<PendingPostItem>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let scope_clause = category_scope_clause(scope);
        let sql = format!(
            "SELECT p.id, p.thread_id, t.title, t.slug, c.name, p.post_number,
                    p.author_id, u.username, p.body_md, p.created_at
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             JOIN categories c ON c.id = t.category_id
             JOIN users u ON u.id = p.author_id
             WHERE p.pending_approval = 1
               AND p.deleted_at IS NULL
               AND t.deleted_at IS NULL{scope_clause}
             ORDER BY p.created_at DESC
             LIMIT ?1"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit.clamp(1, 200) as i64], |r| {
            let body_md: String = r.get(8)?;
            let created_raw: String = r.get(9)?;
            Ok(PendingPostItem {
                post_id: r.get(0)?,
                thread_id: r.get(1)?,
                thread_title: r.get(2)?,
                thread_slug: r.get(3)?,
                category_name: r.get(4)?,
                is_first_post: r.get::<_, i64>(5)? == 1,
                author_id: r.get(6)?,
                author_name: r.get(7)?,
                snippet: plain_snippet(&body_md, 220),
                created_ago: format_relative_time(&created_raw, &language),
            })
        })?;
        rows.collect()
    }

    pub fn approve_pending_post(
        &self,
        post_id: i64,
        actor_id: i64,
    ) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(i64, String, i64, i64, String)> = conn
            .query_row(
                "SELECT p.thread_id, t.slug, p.post_number, p.author_id, t.title
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1
                   AND p.pending_approval = 1
                   AND p.deleted_at IS NULL
                   AND t.deleted_at IS NULL",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((thread_id, slug, post_number, author_id, title)) = row else {
            return Ok(None);
        };
        conn.execute(
            "UPDATE posts SET pending_approval = 0, is_hidden = 0 WHERE id = ?1",
            params![post_id],
        )?;
        if post_number == 1 {
            conn.execute(
                "UPDATE threads SET pending_approval = 0 WHERE id = ?1",
                params![thread_id],
            )?;
        }
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &[author_id])?;
        record_audit_log(&conn, actor_id, "approve_post", "post", post_id, &title)?;
        Ok(Some((thread_id, slug)))
    }

    pub fn reject_pending_post(&self, post_id: i64, actor_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT p.thread_id, p.post_number, t.title
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1
                   AND p.pending_approval = 1
                   AND p.deleted_at IS NULL
                   AND t.deleted_at IS NULL",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((thread_id, post_number, title)) = row else {
            return Ok(false);
        };
        let mut authors_stmt =
            conn.prepare("SELECT DISTINCT author_id FROM posts WHERE thread_id = ?1")?;
        let author_ids: Vec<i64> = authors_stmt
            .query_map(params![thread_id], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(authors_stmt);

        let now = Utc::now().to_rfc3339();
        if post_number == 1 {
            conn.execute(
                "UPDATE threads SET deleted_at = ?1, deleted_by = ?2, pending_approval = 0 WHERE id = ?3",
                params![now, actor_id, thread_id],
            )?;
            conn.execute(
                "UPDATE posts SET pending_approval = 0 WHERE id = ?1",
                params![post_id],
            )?;
        } else {
            conn.execute(
                "UPDATE posts SET deleted_at = ?1, deleted_by = ?2, pending_approval = 0 WHERE id = ?3",
                params![now, actor_id, post_id],
            )?;
        }
        recompute_thread_and_fts(&conn, thread_id)?;
        recompute_user_post_counts(&conn, &author_ids)?;
        record_audit_log(&conn, actor_id, "reject_pending", "post", post_id, &title)?;
        Ok(true)
    }

    pub fn clean_spam_user(
        &self,
        target_user_id: i64,
        actor_id: i64,
        actor_is_admin: bool,
    ) -> Result<Option<(String, usize, usize)>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let row: rusqlite::Result<(String, i64, i64)> = tx.query_row(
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

        let now = Utc::now().to_rfc3339();
        tx.execute(
            "UPDATE users SET is_banned = 1 WHERE id = ?1",
            params![target_user_id],
        )?;
        tx.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![target_user_id],
        )?;

        let mut thread_ids = HashSet::new();
        let mut t_stmt =
            tx.prepare("SELECT id FROM threads WHERE author_id = ?1 AND deleted_at IS NULL")?;
        for id in t_stmt.query_map(params![target_user_id], |r| r.get::<_, i64>(0))? {
            thread_ids.insert(id?);
        }
        drop(t_stmt);

        let mut affected_threads = thread_ids.clone();
        let mut rt_stmt = tx.prepare(
            "SELECT DISTINCT thread_id FROM posts WHERE author_id = ?1 AND deleted_at IS NULL",
        )?;
        for id in rt_stmt.query_map(params![target_user_id], |r| r.get::<_, i64>(0))? {
            affected_threads.insert(id?);
        }
        drop(rt_stmt);

        let mut affected_authors = vec![target_user_id];
        for &tid in &thread_ids {
            let mut a_stmt =
                tx.prepare("SELECT DISTINCT author_id FROM posts WHERE thread_id = ?1")?;
            for uid in a_stmt.query_map(params![tid], |r| r.get::<_, i64>(0))? {
                affected_authors.push(uid?);
            }
            drop(a_stmt);
        }

        let deleted_threads = tx.execute(
            "UPDATE threads
             SET deleted_at = ?1, deleted_by = ?2, pending_approval = 0
             WHERE author_id = ?3 AND deleted_at IS NULL",
            params![now, actor_id, target_user_id],
        )?;
        let deleted_posts = tx.execute(
            "UPDATE posts
             SET deleted_at = ?1, deleted_by = ?2, pending_approval = 0
             WHERE author_id = ?3 AND deleted_at IS NULL",
            params![now, actor_id, target_user_id],
        )?;
        tx.execute(
            "UPDATE post_reports SET status = 'resolved'
             WHERE status = 'open'
               AND post_id IN (SELECT id FROM posts WHERE author_id = ?1)",
            params![target_user_id],
        )?;

        for tid in affected_threads {
            recompute_thread_and_fts(&tx, tid)?;
        }
        recompute_user_post_counts(&tx, &affected_authors)?;
        record_audit_log(
            &tx,
            actor_id,
            "clean_spam",
            "user",
            target_user_id,
            &format!("{username} ({deleted_threads} threads, {deleted_posts} posts)"),
        )?;
        tx.commit()?;
        Ok(Some((username, deleted_threads, deleted_posts)))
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
            "staff" => {
                "(u.is_admin = 1 OR COALESCE(u.is_moderator, 0) = 1 OR EXISTS(SELECT 1 FROM forum_moderators fm WHERE fm.user_id = u.id))"
            }
            "moderators" => {
                "(COALESCE(u.is_moderator, 0) = 1 OR EXISTS(SELECT 1 FROM forum_moderators fm WHERE fm.user_id = u.id))"
            }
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
                        EXISTS(SELECT 1 FROM user_mutes m WHERE m.user_id=u.id AND m.expires_at>?1) AS is_muted,
                        (SELECT COUNT(*) FROM user_sessions s WHERE s.user_id = u.id AND s.expires_at > ?1) AS active_sessions,
                        (SELECT COUNT(*) FROM forum_moderators fm WHERE fm.user_id = u.id) AS forum_scope_count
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
                    forum_scope_count: r.get(14)?,
                    is_banned: r.get::<_, i64>(8)? == 1,
                    is_muted: r.get::<_, i64>(12)? == 1,
                    email_verified: verified_at.as_deref().is_some_and(|s| !s.is_empty()),
                    post_count: r.get(10)?,
                    active_sessions: r.get(13)?,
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
                        EXISTS(SELECT 1 FROM user_mutes m WHERE m.user_id=u.id AND m.expires_at>?2) AS is_muted,
                        (SELECT COUNT(*) FROM user_sessions s WHERE s.user_id = u.id AND s.expires_at > ?2) AS active_sessions,
                        (SELECT COUNT(*) FROM forum_moderators fm WHERE fm.user_id = u.id) AS forum_scope_count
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
                    forum_scope_count: r.get(14)?,
                    is_banned: r.get::<_, i64>(8)? == 1,
                    is_muted: r.get::<_, i64>(12)? == 1,
                    email_verified: verified_at.as_deref().is_some_and(|s| !s.is_empty()),
                    post_count: r.get(10)?,
                    active_sessions: r.get(13)?,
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
        let total_threads: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL AND pending_approval = 0",
            [],
            |r| r.get(0),
        )?;
        let new_threads_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL AND pending_approval = 0 AND created_at >= ?1",
            params![since_7d],
            |r| r.get(0),
        )?;
        let total_posts: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.deleted_at IS NULL AND t.deleted_at IS NULL AND p.pending_approval = 0 AND t.pending_approval = 0",
            [],
            |r| r.get(0),
        )?;
        let total_categories: i64 =
            conn.query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
        let open_reports: i64 = conn.query_row(
            "SELECT COUNT(*) FROM post_reports WHERE status = 'open'",
            [],
            |r| r.get(0),
        )?;
        let pending_approvals: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.pending_approval = 1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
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
            pending_approvals,
            banned_users,
            active_sessions,
        })
    }

    pub fn get_post_solution_target(&self, post_id: i64) -> Result<Option<PostSolutionTarget>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT p.thread_id, t.author_id, t.is_locked, p.post_number, p.is_hidden
             FROM posts p
             JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
            params![post_id],
            |r| {
                Ok(PostSolutionTarget {
                    thread_id: r.get(0)?,
                    thread_author_id: r.get(1)?,
                    thread_is_locked: r.get::<_, i64>(2)? == 1,
                    post_number: r.get(3)?,
                    post_is_hidden: r.get::<_, i64>(4)? == 1,
                })
            },
        )
        .optional()
    }

    /// Toggles `post_id` as the accepted solution for its thread.
    /// Returns `Ok(Some((thread_id, slug, is_now_accepted)))` on success, or `Ok(None)` if the post
    /// is missing, deleted, hidden, or is the opening post.
    pub fn toggle_post_solution(
        &self,
        post_id: i64,
        actor_id: i64,
    ) -> Result<Option<(i64, String, bool)>> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(i64, String, i64, i64, Option<i64>)> = conn
            .query_row(
                "SELECT p.thread_id, t.slug, p.post_number, p.is_hidden, t.accepted_post_id
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
                params![post_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((thread_id, slug, post_number, is_hidden, current_accepted)) = row else {
            return Ok(None);
        };
        if post_number <= 1 || is_hidden != 0 {
            return Ok(None);
        }
        let next_accepted = if current_accepted == Some(post_id) {
            None
        } else {
            Some(post_id)
        };
        conn.execute(
            "UPDATE threads SET accepted_post_id = ?1 WHERE id = ?2",
            params![next_accepted, thread_id],
        )?;
        let action = if next_accepted.is_some() {
            "mark_solution"
        } else {
            "unmark_solution"
        };
        record_audit_log(
            &conn,
            actor_id,
            action,
            "post",
            post_id,
            &format!("thread #{thread_id} post #{post_number}"),
        )?;
        Ok(Some((thread_id, slug, next_accepted.is_some())))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PostSolutionTarget {
    pub thread_id: i64,
    pub thread_author_id: i64,
    pub thread_is_locked: bool,
    pub post_number: i64,
    pub post_is_hidden: bool,
}
