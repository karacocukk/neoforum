use super::{db_language, record_audit_log, Db, FollowedReplyEmailTarget, MailSettingsUpdate};
use argon2::{password_hash::PasswordHasher, Argon2};
use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension, Result};

use crate::i18n::format_relative_time;
use crate::mail::{
    api_key_setting_name, default_email_template, hash_token, is_api_provider,
    is_valid_template_key, normalize_mail_log_retention_days, normalize_mail_provider,
    normalize_mailgun_region, normalize_smtp_security, EmailTemplateRow, MailLogEntry,
    MailSettings, API_PROVIDERS, DEFAULT_MAIL_LOG_RETENTION_DAYS, TEMPLATE_KEYS,
};

fn read_mail_log_retention_days(conn: &rusqlite::Connection) -> u16 {
    conn.query_row(
        "SELECT value FROM forum_settings WHERE key = 'mail_log_retention_days'",
        [],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|v| v.trim().parse::<u16>().ok())
    .map(normalize_mail_log_retention_days)
    .unwrap_or(DEFAULT_MAIL_LOG_RETENTION_DAYS)
}

fn prune_mail_logs_conn(conn: &rusqlite::Connection, retention_days: u16) -> Result<usize> {
    let mut deleted = 0usize;
    if retention_days > 0 {
        let cutoff = (Utc::now() - Duration::days(i64::from(retention_days))).to_rfc3339();
        deleted += conn.execute(
            "DELETE FROM mail_logs WHERE created_at < ?1",
            params![cutoff],
        )?;
    }
    deleted += conn.execute(
        "DELETE FROM mail_logs WHERE id NOT IN (SELECT id FROM mail_logs ORDER BY id DESC LIMIT 100)",
        [],
    )?;
    Ok(deleted)
}

impl Db {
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
            send_followed_reply_emails: get("send_followed_reply_emails", "0") == "1",
            log_retention_days: read_mail_log_retention_days(&conn),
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
        upsert(
            "send_followed_reply_emails",
            if update.send_followed_reply_emails {
                "1"
            } else {
                "0"
            },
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
            let retention_days = read_mail_log_retention_days(&conn);
            let _ = prune_mail_logs_conn(&conn, retention_days);
        }
    }

    pub fn prune_expired_mail_logs(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let retention_days = read_mail_log_retention_days(&conn);
        prune_mail_logs_conn(&conn, retention_days)
    }

    pub fn update_mail_log_retention(&self, actor_id: i64, days: u16) -> Result<usize> {
        let normalized = normalize_mail_log_retention_days(days);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO forum_settings (key, value) VALUES ('mail_log_retention_days', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![normalized.to_string()],
        )?;
        let pruned = prune_mail_logs_conn(&conn, normalized)?;
        record_audit_log(
            &conn,
            actor_id,
            "update_mail_log_retention",
            "settings",
            0,
            &format!("days={normalized}, pruned={pruned}"),
        )?;
        Ok(pruned)
    }

    pub fn clear_mail_logs(&self, actor_id: i64) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM mail_logs", [])?;
        record_audit_log(
            &conn,
            actor_id,
            "clear_mail_logs",
            "mail_logs",
            0,
            &format!("deleted={deleted}"),
        )?;
        Ok(deleted)
    }

    pub fn list_recent_mail_logs(&self, limit: usize) -> Result<Vec<MailLogEntry>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let retention_days = read_mail_log_retention_days(&conn);
        let cutoff = if retention_days > 0 {
            (Utc::now() - Duration::days(i64::from(retention_days))).to_rfc3339()
        } else {
            String::new()
        };
        let mut stmt = conn.prepare(
            "SELECT id, template_key, recipient, provider, status, error_message, created_at
             FROM mail_logs
             WHERE (?1 = '' OR created_at >= ?1)
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![cutoff, limit as i64], |r| {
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
        let token_hash = hash_token(raw_token);
        let now = Utc::now().to_rfc3339();
        let token_exists: bool = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM auth_tokens t
                    JOIN users u ON u.id = t.user_id
                    WHERE t.token_hash = ?1 AND t.purpose = 'password_reset'
                      AND t.used_at IS NULL AND t.expires_at > ?2
                      AND COALESCE(u.is_banned, 0) = 0
                 )",
                params![token_hash, now],
                |r| r.get(0),
            )?
        };
        if !token_exists {
            return Ok(None);
        }
        // Hash outside the SQLite mutex so concurrent requests stay responsive.
        let new_hash = Argon2::default()
            .hash_password(new_password.as_bytes())
            .map_err(|_| rusqlite::Error::InvalidParameterName("password hashing failed".into()))?
            .to_string();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let row: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT t.id, u.id, u.username
                 FROM auth_tokens t
                 JOIN users u ON u.id = t.user_id
                 WHERE t.token_hash = ?1 AND t.purpose = 'password_reset'
                   AND t.used_at IS NULL AND t.expires_at > ?2
                   AND COALESCE(u.is_banned, 0) = 0",
                params![token_hash, now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((token_id, user_id, username)) = row else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE auth_tokens SET used_at = ?1 WHERE id = ?2",
            params![now, token_id],
        )?;
        tx.execute(
            "UPDATE users SET password_hash = ?1, email_verified_at = COALESCE(email_verified_at, ?2) WHERE id = ?3",
            params![new_hash, now, user_id],
        )?;
        let _ = tx.execute(
            "UPDATE forum_admins SET password_hash = ?1 WHERE user_id = ?2",
            params![new_hash, user_id],
        );
        tx.execute(
            "DELETE FROM user_sessions WHERE user_id = ?1",
            params![user_id],
        )?;
        let _ = tx.execute(
            "DELETE FROM admin_sessions WHERE admin_id IN (SELECT id FROM forum_admins WHERE user_id = ?1)",
            params![user_id],
        );
        tx.commit()?;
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

    pub fn collect_followed_reply_email_targets(
        &self,
        thread_id: i64,
        reply_author_id: i64,
        require_verified: bool,
    ) -> Result<Vec<FollowedReplyEmailTarget>> {
        struct RawCandidate {
            user_id: i64,
            username: String,
            email: String,
            unsub_token: String,
            is_admin: bool,
            is_moderator: bool,
            thread_title: String,
            thread_slug: String,
        }
        let candidates: Vec<RawCandidate> = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT u.id, u.username, COALESCE(u.email, ''), COALESCE(u.email_unsub_token, ''),
                        u.is_admin, COALESCE(u.is_moderator, 0), t.title, t.slug
                 FROM thread_follows f
                 JOIN users u ON u.id = f.user_id
                 JOIN threads t ON t.id = f.thread_id
                 LEFT JOIN thread_read_state r ON r.user_id = f.user_id AND r.thread_id = f.thread_id
                 WHERE f.thread_id = ?1
                   AND t.deleted_at IS NULL
                   AND u.id <> ?2
                   AND COALESCE(u.is_banned, 0) = 0
                   AND TRIM(COALESCE(u.email, '')) <> ''
                   AND COALESCE(u.email_followed_replies, 1) = 1
                   AND (?3 = 0 OR u.email_verified_at IS NOT NULL)
                   AND (f.last_emailed_at IS NULL OR COALESCE(r.read_at, '') >= f.last_emailed_at)
                 LIMIT 50",
            )?;
            let rows = stmt
                .query_map(
                    params![thread_id, reply_author_id, i64::from(require_verified)],
                    |r| {
                        Ok(RawCandidate {
                            user_id: r.get(0)?,
                            username: r.get(1)?,
                            email: r.get(2)?,
                            unsub_token: r.get(3)?,
                            is_admin: r.get::<_, i64>(4)? != 0,
                            is_moderator: r.get::<_, i64>(5)? != 0,
                            thread_title: r.get(6)?,
                            thread_slug: r.get(7)?,
                        })
                    },
                )?
                .collect::<Result<Vec<_>>>()?;
            rows
        };

        let now = Utc::now().to_rfc3339();
        let mut out = Vec::new();
        for cand in candidates {
            let actor = crate::permissions::Actor {
                user_id: Some(cand.user_id),
                is_admin: cand.is_admin,
                is_moderator: cand.is_moderator,
                is_forum_moderator: false,
                is_banned: false,
            };
            if !self.can_view_thread(thread_id, actor)? {
                continue;
            }
            let conn = self.conn.lock().unwrap();
            let token = if cand.unsub_token.len() >= 32 {
                cand.unsub_token
            } else {
                let generated = crate::security::generate_token();
                conn.execute(
                    "UPDATE users SET email_unsub_token = ?1 WHERE id = ?2",
                    params![generated, cand.user_id],
                )?;
                generated
            };
            conn.execute(
                "UPDATE thread_follows SET last_emailed_at = ?1 WHERE user_id = ?2 AND thread_id = ?3",
                params![now, cand.user_id, thread_id],
            )?;
            out.push(FollowedReplyEmailTarget {
                user_id: cand.user_id,
                username: cand.username,
                email: cand.email,
                unsub_token: token,
                thread_title: cand.thread_title,
                thread_slug: cand.thread_slug,
            });
        }
        Ok(out)
    }

    pub fn lookup_unsub_token_info(
        &self,
        token: &str,
        thread_id: Option<i64>,
    ) -> Result<Option<(String, Option<String>)>> {
        let token = token.trim();
        if token.len() < 32 {
            return Ok(None);
        }
        let user_row: Option<(i64, String)> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT id, username FROM users WHERE email_unsub_token = ?1",
                params![token],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        };
        let Some((user_id, username)) = user_row else {
            return Ok(None);
        };
        let actor = self.actor_for_user(user_id)?;
        let thread_title = if let Some(tid) = thread_id {
            if self.can_view_thread(tid, actor)? {
                let conn = self.conn.lock().unwrap();
                conn.query_row(
                    "SELECT title FROM threads WHERE id = ?1 AND deleted_at IS NULL",
                    params![tid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            } else {
                None
            }
        } else {
            None
        };
        Ok(Some((username, thread_title)))
    }

    pub fn unsubscribe_by_token(
        &self,
        token: &str,
        thread_id: Option<i64>,
    ) -> Result<Option<(String, bool)>> {
        let token = token.trim();
        if token.len() < 32 {
            return Ok(None);
        }
        let conn = self.conn.lock().unwrap();
        let user: Option<(i64, String)> = conn
            .query_row(
                "SELECT id, username FROM users WHERE email_unsub_token = ?1",
                params![token],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((user_id, username)) = user else {
            return Ok(None);
        };
        if let Some(tid) = thread_id {
            conn.execute(
                "DELETE FROM thread_follows WHERE user_id = ?1 AND thread_id = ?2",
                params![user_id, tid],
            )?;
            Ok(Some((username, true)))
        } else {
            conn.execute(
                "UPDATE users SET email_followed_replies = 0 WHERE id = ?1",
                params![user_id],
            )?;
            Ok(Some((username, false)))
        }
    }
}
