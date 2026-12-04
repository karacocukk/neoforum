use super::{db_language, record_audit_log, Db};
use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension, Result};
use std::collections::HashSet;

use crate::i18n::{format_joined_date, format_relative_time};
use crate::markdown::plain_snippet;
use crate::models::{AdminDashboardMetrics, AdminMemberRow, AuditLogEntry, ReportItem};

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
        let changed = conn.execute(
            "UPDATE posts SET is_hidden=?1 WHERE id=?2",
            params![hidden as i64, post_id],
        )?;
        if changed > 0 {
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
                        EXISTS(SELECT 1 FROM user_mutes m WHERE m.user_id=u.id AND m.expires_at>?1) AS is_muted,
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
}
