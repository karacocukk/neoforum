use super::{db_language, parse_age_hours, record_audit_log, split_thread_tags, Db};
use chrono::Utc;
use rusqlite::{
    params, params_from_iter, Connection, OptionalExtension, Result, TransactionBehavior,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const VIEW_WINDOW_SECONDS: i64 = 24 * 60 * 60;
const VIEW_PRUNE_INTERVAL_SECONDS: i64 = 5 * 60;
const MAX_RECENT_VIEW_KEYS: usize = 50_000;

struct ViewTrackerInner {
    recent_views: HashMap<(i64, String), i64>,
    pending_deltas: HashMap<i64, i64>,
    last_pruned_at: i64,
}

/// In-memory thread view deduplicator and write batcher.
/// Keeps thread GET requests read-only on SQLite by buffering unique 24-hour
/// views in memory and flushing them periodically in one WAL transaction.
#[derive(Clone)]
pub struct ViewTracker {
    inner: Arc<Mutex<ViewTrackerInner>>,
}

impl Default for ViewTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewTracker {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(ViewTrackerInner {
                recent_views: HashMap::new(),
                pending_deltas: HashMap::new(),
                last_pruned_at: 0,
            })),
        }
    }

    pub fn record_view(&self, thread_id: i64, viewer_hash: &str, now: i64) -> bool {
        let cutoff = now - VIEW_WINDOW_SECONDS;
        let mut inner = self.inner.lock().unwrap();

        if now - inner.last_pruned_at >= VIEW_PRUNE_INTERVAL_SECONDS
            || inner.recent_views.len() >= MAX_RECENT_VIEW_KEYS
        {
            inner
                .recent_views
                .retain(|_, last_seen| *last_seen > cutoff);
            inner.last_pruned_at = now;
            if inner.recent_views.len() >= MAX_RECENT_VIEW_KEYS {
                // Bound memory under extreme bot floods without losing pending deltas.
                inner.recent_views.clear();
            }
        }

        let key = (thread_id, viewer_hash.to_string());
        let should_count = match inner.recent_views.get(&key) {
            Some(&last_seen) => last_seen <= cutoff,
            None => true,
        };
        inner.recent_views.insert(key, now);

        if should_count {
            *inner.pending_deltas.entry(thread_id).or_insert(0) += 1;
        }
        should_count
    }

    pub fn pending_count_for(&self, thread_id: i64) -> i64 {
        let inner = self.inner.lock().unwrap();
        inner.pending_deltas.get(&thread_id).copied().unwrap_or(0)
    }

    pub fn drain_deltas(&self) -> Vec<(i64, i64)> {
        let mut inner = self.inner.lock().unwrap();
        std::mem::take(&mut inner.pending_deltas)
            .into_iter()
            .filter(|&(_, delta)| delta > 0)
            .collect()
    }

    pub fn flush_to_db(&self, db: &Db) -> Result<usize> {
        let deltas = self.drain_deltas();
        if deltas.is_empty() {
            return Ok(0);
        }
        match db.apply_thread_view_deltas(&deltas) {
            Ok(updated) => Ok(updated),
            Err(err) => {
                // Re-queue drained deltas so counts are not dropped on transient DB errors.
                let mut inner = self.inner.lock().unwrap();
                for (thread_id, delta) in deltas {
                    *inner.pending_deltas.entry(thread_id).or_insert(0) += delta;
                }
                Err(err)
            }
        }
    }
}

pub(crate) fn compute_trending_score(
    reply_count: i64,
    participant_count: i64,
    reaction_count: i64,
    view_count: i64,
    created_age_hours: f64,
    last_post_age_hours: f64,
) -> f64 {
    let extra_participants = (participant_count - 1).max(0) as f64;
    let effective_age_hours =
        (created_age_hours.max(0.0) * 0.30) + (last_post_age_hours.max(0.0) * 0.70);
    let engagement = reply_count.max(0) as f64 * 2.0
        + extra_participants * 3.5
        + reaction_count.max(0) as f64 * 1.8
        + view_count.max(0) as f64 * 0.04;
    engagement / (effective_age_hours + 2.0).powf(1.45)
}

use crate::i18n::{
    format_exact_date, format_joined_date, format_reaction_count, format_relative_time, UiText,
};
use crate::markdown::{plain_snippet, render_safe_markdown, slugify};
use crate::models::{
    BookmarkItem, EditablePost, ForumStats, PostView, ReactionCount, SearchHit, ThreadDetail,
    ThreadPreview, ThreadSummary,
};
use crate::permissions::Actor;

struct NewThread<'a> {
    category_id: i64,
    author_id: i64,
    title: &'a str,
    tags: &'a [String],
    prefix: Option<&'a str>,
    body_md: &'a str,
    is_wiki: bool,
    pending_approval: bool,
}

impl Db {
    pub fn get_stats(&self) -> Result<ForumStats> {
        let conn = self.conn.lock().unwrap();
        let total_threads: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL AND pending_approval = 0",
            [],
            |r| r.get(0),
        )?;
        let total_posts: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.deleted_at IS NULL AND t.deleted_at IS NULL AND p.pending_approval = 0 AND t.pending_approval = 0",
            [],
            |r| r.get(0),
        )?;
        let total_users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let unanswered_threads: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL AND pending_approval = 0 AND reply_count = 0",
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
        let analytics_ga_id = crate::security::normalize_ga_measurement_id(
            &conn
                .query_row(
                    "SELECT value FROM forum_settings WHERE key = 'analytics_ga_id'",
                    [],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default(),
        );
        Ok(ForumStats {
            total_threads,
            total_posts,
            total_users,
            unanswered_threads,
            site_tagline,
            announcement_text,
            announcement_style,
            analytics_ga_id,
        })
    }

    pub fn get_thread_canonical(&self, thread_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let res = conn.query_row(
            "SELECT id, slug FROM threads WHERE id = ?1 AND deleted_at IS NULL",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match res {
            Ok(pair) => Ok(Some(pair)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn fetch_all_thread_summaries(
        &self,
        category_slug: Option<&str>,
    ) -> Result<Vec<ThreadSummary>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let sql = "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, c.icon, c.accent_color,
                u.username, u.initials, u.avatar_color, COALESCE(u.avatar_url, ''),
                lp.username, lp.initials, lp.avatar_color, COALESCE(lp.avatar_url, ''),
                t.reply_count, t.view_count, t.reaction_count,
                t.created_at, t.last_post_at, t.is_pinned, t.is_locked, t.is_wiki,
                COALESCE((
                    SELECT COUNT(DISTINCT p.author_id)
                    FROM posts p
                    WHERE p.thread_id = t.id AND p.deleted_at IS NULL AND p.is_hidden = 0
                ), 1),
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
            WHERE t.deleted_at IS NULL AND t.pending_approval = 0 AND (?1 IS NULL OR c.slug = ?1)
            ORDER BY t.is_pinned DESC, t.last_post_at DESC
        ";
        let mut stmt = conn.prepare(sql)?;
        let now = Utc::now();

        let rows = stmt.query_map(params![category_slug], |row| {
            let created_raw: String = row.get(21)?;
            let last_raw: String = row.get(22)?;
            let reply_count: i64 = row.get(18)?;
            let view_count: i64 = row.get(19)?;
            let reaction_count: i64 = row.get(20)?;
            let is_pinned = row.get::<_, i64>(23)? == 1;
            let is_locked = row.get::<_, i64>(24)? == 1;
            let is_wiki = row.get::<_, i64>(25)? == 1;
            let participant_count: i64 = row.get(26)?;

            let created_age_hours = parse_age_hours(&created_raw, now);
            let last_post_age_hours = parse_age_hours(&last_raw, now);
            let score = compute_trending_score(
                reply_count,
                participant_count,
                reaction_count,
                view_count,
                created_age_hours,
                last_post_age_hours,
            );

            Ok(ThreadSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                slug: row.get(2)?,
                prefix: row.get(3)?,
                prefix_color: row.get(4)?,
                tags: split_thread_tags(&row.get::<_, String>(27)?),
                category_id: row.get(5)?,
                category_name: row.get(6)?,
                category_slug: row.get(7)?,
                category_icon: row.get(8)?,
                category_color: row.get(9)?,
                author_name: row.get(10)?,
                author_initials: row.get(11)?,
                author_color: row.get(12)?,
                author_avatar_url: row.get(13)?,
                last_poster_name: row.get(14)?,
                last_poster_initials: row.get(15)?,
                last_poster_color: row.get(16)?,
                last_poster_avatar_url: row.get(17)?,
                reply_count,
                view_count,
                reaction_count,
                created_ago: format_relative_time(&created_raw, &language),
                last_post_ago: format_relative_time(&last_raw, &language),
                is_pinned,
                is_locked,
                is_wiki,
                accepted_post_id: row.get(28)?,
                needs_reply_slot: false,
                is_unread: false,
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

    pub fn list_category_threads_for(
        &self,
        category_slug: &str,
        actor: Actor,
    ) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(self
            .fetch_all_thread_summaries(Some(category_slug))?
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

    pub fn list_popular_for(&self, actor: Actor) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        let mut threads: Vec<_> = self
            .fetch_all_thread_summaries(None)?
            .into_iter()
            .filter(|thread| visible.contains(&thread.category_id))
            .collect();
        threads.sort_by(|a, b| {
            (b.reaction_count + b.reply_count)
                .cmp(&(a.reaction_count + a.reply_count))
                .then_with(|| b.view_count.cmp(&a.view_count))
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(threads)
    }

    pub fn list_guides_for(&self, actor: Actor) -> Result<Vec<ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        Ok(self
            .fetch_all_thread_summaries(None)?
            .into_iter()
            .filter(|t| t.is_wiki && visible.contains(&t.category_id))
            .collect())
    }

    pub fn apply_thread_view_deltas(&self, deltas: &[(i64, i64)]) -> Result<usize> {
        if deltas.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut updated = 0usize;
        {
            let mut stmt = tx.prepare(
                "UPDATE threads SET view_count = view_count + ?1 WHERE id = ?2 AND deleted_at IS NULL",
            )?;
            for &(thread_id, delta) in deltas {
                if delta > 0 {
                    updated += stmt.execute(params![delta, thread_id])?;
                }
            }
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn record_thread_view_at(
        &self,
        thread_id: i64,
        viewer_hash: &str,
        now: i64,
    ) -> Result<bool> {
        let cutoff = now - VIEW_WINDOW_SECONDS;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Only keep visitor keys for the active deduplication window.
        tx.execute(
            "DELETE FROM thread_views WHERE last_viewed_at <= ?1",
            params![cutoff],
        )?;
        let previous_view = tx
            .query_row(
                "SELECT last_viewed_at FROM thread_views
                 WHERE thread_id = ?1 AND viewer_hash = ?2",
                params![thread_id, viewer_hash],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let should_count = previous_view.is_none_or(|last_viewed_at| last_viewed_at <= cutoff);
        tx.execute(
            "INSERT INTO thread_views (thread_id, viewer_hash, last_viewed_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(thread_id, viewer_hash) DO UPDATE
             SET last_viewed_at = excluded.last_viewed_at",
            params![thread_id, viewer_hash, now],
        )?;

        let counted = if should_count {
            tx.execute(
                "UPDATE threads SET view_count = view_count + 1 WHERE id = ?1",
                params![thread_id],
            )? > 0
        } else {
            false
        };
        tx.commit()?;
        Ok(counted)
    }

    pub fn get_thread_and_posts(
        &self,
        thread_id: i64,
        sort_by_reactions: bool,
    ) -> Result<Option<(ThreadDetail, Vec<PostView>)>> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut t_stmt = conn.prepare(
            "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, u.username, t.author_id,
                t.view_count, t.reply_count, t.is_pinned, t.is_locked, t.is_wiki, t.created_at, t.reaction_count,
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
            WHERE t.id = ?1 AND t.deleted_at IS NULL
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
            tags: split_thread_tags(&row.get::<_, String>(17)?),
            category_id: row.get(5)?,
            category_name: row.get(6)?,
            category_slug: row.get(7)?,
            author_id: op_user_id,
            author_name: row.get(8)?,
            view_count: row.get(10)?,
            reply_count: row.get(11)?,
            is_pinned: row.get::<_, i64>(12)? == 1,
            is_locked: row.get::<_, i64>(13)? == 1,
            is_wiki: row.get::<_, i64>(14)? == 1,
            accepted_post_id: row.get(18)?,
            created_display: format_relative_time(&created_raw, &language),
            created_at_raw: created_raw,
            reaction_count: row.get(16)?,
            last_post_id: 0,
        };
        drop(rows);
        drop(t_stmt);

        let mut p_stmt = conn.prepare(
            "
            SELECT
                p.id, p.thread_id, p.post_number, p.author_id,
                u.username, u.initials, u.avatar_color, COALESCE(u.avatar_url, ''), u.role_label, u.signature, u.created_at, u.post_count,
                p.body_md, p.body_html, p.created_at, p.edited_at, p.is_hidden
            FROM posts p
            JOIN users u ON p.author_id = u.id
            WHERE p.thread_id = ?1 AND p.deleted_at IS NULL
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
            avatar_url: String,
            role_label: String,
            signature: Option<String>,
            joined_at: String,
            post_count: i64,
            body_md: String,
            body_html: String,
            created_at: String,
            edited_at: Option<String>,
            is_hidden: bool,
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
                    avatar_url: r.get(7)?,
                    role_label: r.get(8)?,
                    signature: r.get(9)?,
                    joined_at: r.get(10)?,
                    post_count: r.get(11)?,
                    body_md: r.get(12)?,
                    body_html: r.get(13)?,
                    created_at: r.get(14)?,
                    edited_at: r.get(15)?,
                    is_hidden: r.get::<_, i64>(16)? == 1,
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        let mut reaction_counts: HashMap<i64, HashMap<String, i64>> = HashMap::new();
        {
            let mut r_stmt = conn.prepare(
                "SELECT pr.post_id, pr.kind, pr.count
                 FROM post_reactions pr
                 JOIN posts p ON p.id = pr.post_id
                 WHERE p.thread_id = ?1 AND p.deleted_at IS NULL",
            )?;
            let r_rows = r_stmt.query_map(params![thread_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in r_rows {
                let (pid, kind, count) = row?;
                reaction_counts.entry(pid).or_default().insert(kind, count);
            }
        }
        // Release the SQLite lock before running Markdown plain-text extraction.
        drop(p_stmt);
        drop(conn);

        let ui = UiText::new(&language);
        let reaction_defs = [
            ("like", "like", ui.reaction_like),
            ("love", "love", ui.reaction_love),
            ("haha", "haha", ui.reaction_haha),
            ("wow", "wow", ui.reaction_wow),
            ("insight", "insight", ui.reaction_helpful),
        ];

        let mut posts = Vec::with_capacity(raw_posts.len());
        let now = Utc::now();
        for RawPostRow {
            id: pid,
            thread_id: tid,
            post_number: pnum,
            author_id: uid,
            username: uname,
            initials: init,
            avatar_color: color,
            avatar_url,
            role_label: role,
            signature: sig,
            joined_at: u_joined,
            post_count: uposts,
            body_md,
            body_html,
            created_at,
            edited_at,
            is_hidden,
        } in raw_posts
        {
            let post_counts = reaction_counts.get(&pid);
            let reactions: Vec<ReactionCount> = reaction_defs
                .iter()
                .map(|(kind, emoji, label)| ReactionCount {
                    kind: (*kind).to_string(),
                    emoji: (*emoji).to_string(),
                    label: label.clone(),
                    count: post_counts.and_then(|m| m.get(*kind)).copied().unwrap_or(0),
                })
                .collect();
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let is_recent = parse_age_hours(&created_at, now) <= 3.0;
            let body_text = crate::markdown::plain_text(&body_md);
            let quote_text = crate::markdown::truncate_plain_text(&body_text, 180);
            thread.last_post_id = pid;
            posts.push(PostView {
                id: pid,
                thread_id: tid,
                post_number: pnum,
                author_id: uid,
                author_name: uname,
                author_avatar_url: avatar_url,
                author_initials: init,
                author_color: color,
                author_role: role,
                author_signature: sig,
                author_joined: format_joined_date(&u_joined, &language),
                author_posts: uposts,
                is_op: uid == op_user_id,
                is_first_post: pnum == 1,
                body_html,
                body_text,
                quote_text,
                created_ago: format_relative_time(&created_at, &language),
                created_exact: format_exact_date(&created_at, &language),
                created_at_raw: created_at.clone(),
                edited_at_raw: edited_at.clone(),
                is_hidden,
                edited_ago: edited_at
                    .as_deref()
                    .map(|ts| format_relative_time(ts, &language)),
                is_recent,
                is_bookmarked: false,
                is_reported: false,
                can_edit: false,
                is_accepted_answer: Some(pid) == thread.accepted_post_id && !is_hidden && pnum > 1,
                can_mark_solution: false,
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
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1 AND p.is_hidden = 0 AND p.deleted_at IS NULL
            WHERE t.id = ?1 AND t.deleted_at IS NULL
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

    pub fn react_to_post(
        &self,
        post_id: i64,
        user_id: i64,
        kind: &str,
    ) -> Result<Vec<ReactionCount>> {
        let allowed = match kind {
            "like" | "love" | "haha" | "wow" | "insight" => kind,
            _ => "like",
        };
        let conn = self.conn.lock().unwrap();
        let thread_id: i64 = conn.query_row(
            "SELECT p.thread_id
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
            params![post_id],
            |r| r.get(0),
        )?;
        let existing: Option<String> = match conn.query_row(
            "SELECT kind FROM post_user_reactions WHERE post_id = ?1 AND user_id = ?2",
            params![post_id, user_id],
            |r| r.get(0),
        ) {
            Ok(k) => Some(k),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(err) => return Err(err),
        };
        let now = Utc::now().to_rfc3339();
        match existing.as_deref() {
            None => {
                conn.execute(
                    "INSERT INTO post_user_reactions (post_id, user_id, kind, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![post_id, user_id, allowed, now],
                )?;
                conn.execute(
                    "INSERT INTO post_reactions (post_id, kind, count) VALUES (?1, ?2, 1)
                     ON CONFLICT(post_id, kind) DO UPDATE SET count = count + 1",
                    params![post_id, allowed],
                )?;
                conn.execute(
                    "UPDATE threads SET reaction_count = reaction_count + 1 WHERE id = ?1",
                    params![thread_id],
                )?;
                let post_author: i64 = conn.query_row(
                    "SELECT author_id FROM posts WHERE id=?1",
                    params![post_id],
                    |r| r.get(0),
                )?;
                if post_author != user_id {
                    conn.execute("INSERT OR IGNORE INTO user_notifications(user_id,actor_id,post_id,thread_id,kind,created_at) VALUES(?1,?2,?3,?4,'reaction',?5)", params![post_author,user_id,post_id,thread_id,now])?;
                }
            }
            Some(prev) if prev == allowed => {
                conn.execute(
                    "DELETE FROM post_user_reactions WHERE post_id = ?1 AND user_id = ?2",
                    params![post_id, user_id],
                )?;
                conn.execute(
                    "UPDATE post_reactions SET count = MAX(0, count - 1)
                     WHERE post_id = ?1 AND kind = ?2",
                    params![post_id, prev],
                )?;
                conn.execute(
                    "UPDATE threads SET reaction_count = MAX(0, reaction_count - 1) WHERE id = ?1",
                    params![thread_id],
                )?;
            }
            Some(prev) => {
                conn.execute(
                    "UPDATE post_user_reactions SET kind = ?3, created_at = ?4
                     WHERE post_id = ?1 AND user_id = ?2",
                    params![post_id, user_id, allowed, now],
                )?;
                conn.execute(
                    "UPDATE post_reactions SET count = MAX(0, count - 1)
                     WHERE post_id = ?1 AND kind = ?2",
                    params![post_id, prev],
                )?;
                conn.execute(
                    "INSERT INTO post_reactions (post_id, kind, count) VALUES (?1, ?2, 1)
                     ON CONFLICT(post_id, kind) DO UPDATE SET count = count + 1",
                    params![post_id, allowed],
                )?;
            }
        }
        load_post_reactions(&conn, post_id)
    }

    pub fn should_hold_for_link_approval(
        &self,
        user_id: i64,
        can_moderate: bool,
        body_md: &str,
        own_host: Option<&str>,
    ) -> bool {
        if can_moderate {
            return false;
        }
        if !self.forum_extended_settings().link_approval_enabled {
            return false;
        }
        if !crate::security::contains_external_link(body_md, own_host) {
            return false;
        }
        let conn = self.conn.lock().unwrap();
        let approved_count: i64 = conn
            .query_row(
                "SELECT COUNT(*)
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.author_id = ?1
                   AND p.deleted_at IS NULL
                   AND t.deleted_at IS NULL
                   AND p.is_hidden = 0
                   AND p.pending_approval = 0
                   AND t.pending_approval = 0",
                params![user_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        approved_count < 2
    }

    pub fn is_thread_pending(&self, thread_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COALESCE(pending_approval, 0) FROM threads WHERE id = ?1 AND deleted_at IS NULL",
            params![thread_id],
            |r| Ok(r.get::<_, i64>(0)? == 1),
        )
        .optional()
    }

    pub fn add_reply(&self, thread_id: i64, user_id: i64, body_md: &str) -> Result<PostView> {
        self.add_reply_with_approval(thread_id, user_id, body_md, false)
    }

    pub fn add_reply_with_approval(
        &self,
        thread_id: i64,
        user_id: i64,
        body_md: &str,
        pending_approval: bool,
    ) -> Result<PostView> {
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let op_user_id: i64 = conn.query_row(
            "SELECT author_id FROM threads WHERE id = ?1 AND deleted_at IS NULL",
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
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at, is_hidden, pending_approval)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                thread_id,
                user_id,
                next_num,
                body_md,
                body_html,
                now,
                if pending_approval { 1 } else { 0 }
            ],
        )?;
        let post_id = conn.last_insert_rowid();

        if !pending_approval {
            conn.execute(
                "INSERT OR IGNORE INTO user_notifications(user_id,actor_id,post_id,thread_id,kind,created_at)
                 SELECT f.user_id, ?1, ?2, ?3, 'reply', ?4 FROM thread_follows f
                 WHERE f.thread_id=?3 AND f.user_id<>?1",
                params![user_id, post_id, thread_id, now],
            )?;
            let (mentioned_names, quoted_names) = extract_reply_target_usernames(body_md);
            for name in mentioned_names {
                if let Some(target_id) = conn
                    .query_row(
                        "SELECT id FROM users WHERE id<>?1 AND username=?2 COLLATE NOCASE",
                        params![user_id, name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                {
                    conn.execute("INSERT OR IGNORE INTO user_notifications(user_id,actor_id,post_id,thread_id,kind,created_at) VALUES(?1,?2,?3,?4,'mention',?5)", params![target_id,user_id,post_id,thread_id,now])?;
                }
            }
            for name in quoted_names {
                if let Some(target_id) = conn
                    .query_row(
                        "SELECT id FROM users WHERE id<>?1 AND username=?2 COLLATE NOCASE",
                        params![user_id, name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                {
                    // A direct quote is more specific than the thread-follow reply alert.
                    // Replace it so the same post does not create duplicate notifications.
                    conn.execute(
                        "DELETE FROM user_notifications
                         WHERE user_id=?1 AND actor_id=?2 AND post_id=?3 AND kind='reply'",
                        params![target_id, user_id, post_id],
                    )?;
                    conn.execute("INSERT OR IGNORE INTO user_notifications(user_id,actor_id,post_id,thread_id,kind,created_at) VALUES(?1,?2,?3,?4,'quote',?5)", params![target_id,user_id,post_id,thread_id,now])?;
                }
            }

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
        }

        let (uname, init, color, avatar_url, role, sig, u_joined, uposts): (
            String,
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            i64,
        ) = conn.query_row(
            "SELECT username, initials, avatar_color, COALESCE(avatar_url, ''), role_label, signature, created_at, post_count FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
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
            author_avatar_url: avatar_url,
            author_role: role,
            author_signature: sig,
            author_joined: format_joined_date(&u_joined, &language),
            author_posts: uposts,
            is_op: user_id == op_user_id,
            is_first_post: next_num == 1,
            body_html,
            body_text: crate::markdown::plain_text(body_md),
            quote_text: plain_snippet(body_md, 180),
            created_ago: format_relative_time(&now, &language),
            created_exact: format_exact_date(&now, &language),
            created_at_raw: now.clone(),
            edited_at_raw: None,
            is_hidden: pending_approval,
            edited_ago: None,
            is_recent: true,
            is_bookmarked: false,
            is_reported: false,
            can_edit: true,
            is_accepted_answer: false,
            can_mark_solution: false,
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
        let tags: Vec<String> = prefix
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(|tag| vec![tag.to_string()])
            .unwrap_or_default();
        let prefix = prefix.map(str::trim).filter(|tag| !tag.is_empty());
        self.create_thread_record(NewThread {
            category_id,
            author_id,
            title,
            tags: &tags,
            prefix,
            body_md,
            is_wiki,
            pending_approval: false,
        })
    }

    pub fn create_thread_with_tags(
        &self,
        category_id: i64,
        author_id: i64,
        title: &str,
        tags: &[String],
        body_md: &str,
        is_wiki: bool,
    ) -> Result<(i64, String)> {
        self.create_thread_with_tags_pending(
            category_id,
            author_id,
            title,
            tags,
            body_md,
            is_wiki,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_thread_with_tags_pending(
        &self,
        category_id: i64,
        author_id: i64,
        title: &str,
        tags: &[String],
        body_md: &str,
        is_wiki: bool,
        pending_approval: bool,
    ) -> Result<(i64, String)> {
        // User-entered composer tags stay in thread_tags and render in the meta
        // row. A prefix is only assigned later by an explicit moderation action.
        self.create_thread_record(NewThread {
            category_id,
            author_id,
            title,
            tags,
            prefix: None,
            body_md,
            is_wiki,
            pending_approval,
        })
    }

    fn create_thread_record(&self, new_thread: NewThread<'_>) -> Result<(i64, String)> {
        let NewThread {
            category_id,
            author_id,
            title,
            tags,
            prefix,
            body_md,
            is_wiki,
            pending_approval,
        } = new_thread;
        let conn = self.conn.lock().unwrap();
        let slug = slugify(title);
        let now = Utc::now().to_rfc3339();
        let mut seen = HashSet::new();
        let clean_tags: Vec<&str> = tags
            .iter()
            .map(|tag| tag.trim())
            .filter(|tag| !tag.is_empty())
            .filter(|tag| seen.insert(tag.to_ascii_lowercase()))
            .collect();
        let prefix_color = "#1d5fa7";

        conn.execute(
            "INSERT INTO threads (
                category_id, author_id, title, slug, prefix, prefix_color,
                view_count, reply_count, reaction_count, is_pinned, is_wiki,
                pending_approval, created_at, last_post_at, last_poster_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, 0, 0, ?7, ?8, ?9, ?9, ?2)",
            params![
                category_id,
                author_id,
                title.trim(),
                slug,
                prefix,
                prefix_color,
                if is_wiki { 1 } else { 0 },
                if pending_approval { 1 } else { 0 },
                now
            ],
        )?;
        let thread_id = conn.last_insert_rowid();
        for tag in &clean_tags {
            conn.execute(
                "INSERT OR IGNORE INTO thread_tags (thread_id, tag, created_at)
                 VALUES (?1, ?2, ?3)",
                params![thread_id, tag, now],
            )?;
        }
        let body_html = render_safe_markdown(body_md);

        conn.execute(
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at, is_hidden, pending_approval)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?6)",
            params![
                thread_id,
                author_id,
                body_md,
                body_html,
                now,
                if pending_approval { 1 } else { 0 }
            ],
        )?;
        if !pending_approval {
            conn.execute(
                "UPDATE users SET post_count = post_count + 1 WHERE id = ?1",
                params![author_id],
            )?;
            conn.execute(
                "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
                params![thread_id, title.trim(), body_md],
            )?;
        }

        Ok((thread_id, slug))
    }

    pub fn list_thread_prefixes(&self, category_ids: &[i64], limit: usize) -> Result<Vec<String>> {
        if category_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().unwrap();
        let placeholders = vec!["?"; category_ids.len()].join(",");
        let sql = format!(
            "SELECT TRIM(tt.tag)
             FROM thread_tags tt
             JOIN threads t ON t.id = tt.thread_id
             WHERE t.deleted_at IS NULL
               AND TRIM(tt.tag) <> ''
               AND LENGTH(TRIM(tt.tag)) <= 32
               AND t.category_id IN ({placeholders})
             GROUP BY LOWER(TRIM(tt.tag))
             ORDER BY COUNT(*) DESC, LOWER(TRIM(tt.tag)) ASC
             LIMIT ?"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params_from_iter(
                category_ids
                    .iter()
                    .copied()
                    .chain(std::iter::once(limit as i64)),
            ),
            |row| row.get::<_, String>(0),
        )?;
        rows.collect()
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
            .map(|s| format!("\"{s}\"*"))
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
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1 AND p.is_hidden = 0 AND p.deleted_at IS NULL
            WHERE threads_fts MATCH ?1 AND t.deleted_at IS NULL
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
            "SELECT is_locked FROM threads WHERE id = ?1 AND deleted_at IS NULL",
            params![thread_id],
            |r| r.get(0),
        );
        match res {
            Ok(v) => Ok(Some(v == 1)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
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
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
            params![post_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let (thread_id, slug, post_number) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let rank: usize = conn.query_row(
            "SELECT COUNT(*) FROM posts WHERE thread_id = ?1 AND deleted_at IS NULL AND post_number <= ?2",
            params![thread_id, post_number],
            |r| r.get::<_, i64>(0).map(|v| v.max(1) as usize),
        )?;
        let page = ((rank - 1) / per_page.max(1)) + 1;
        Ok(Some((thread_id, slug, page)))
    }

    pub fn toggle_bookmark(&self, user_id: i64, post_id: i64) -> Result<Option<bool>> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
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
        let actor = self.actor_for_user(user_id)?;
        self.list_user_bookmarks_for(user_id, actor)
    }

    pub fn list_user_bookmarks_for(&self, user_id: i64, actor: Actor) -> Result<Vec<BookmarkItem>> {
        let visible_cats = self.visible_category_ids_for(actor)?;
        let can_see_hidden = actor.can_moderate();
        let conn = self.conn.lock().unwrap();
        let language = db_language(&conn);
        let mut stmt = conn.prepare(
            "SELECT b.post_id, p.thread_id, t.title, u.username, p.body_md, b.created_at, t.category_id, COALESCE(p.is_hidden, 0)
             FROM post_bookmarks b
             JOIN posts p ON p.id = b.post_id
             JOIN threads t ON t.id = p.thread_id
             JOIN users u ON u.id = p.author_id
             WHERE b.user_id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL
             ORDER BY b.created_at DESC
             LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![user_id], |r| {
                let md: String = r.get(4)?;
                let saved_raw: String = r.get(5)?;
                let cat_id: i64 = r.get(6)?;
                let is_hidden = r.get::<_, i64>(7)? == 1;
                Ok((
                    cat_id,
                    is_hidden,
                    BookmarkItem {
                        post_id: r.get(0)?,
                        thread_id: r.get(1)?,
                        thread_title: r.get(2)?,
                        author_name: r.get(3)?,
                        snippet: plain_snippet(&md, 140),
                        saved_ago: format_relative_time(&saved_raw, &language),
                    },
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, is_hidden, _)| {
                visible_cats.contains(cat_id) && (can_see_hidden || !is_hidden)
            })
            .map(|(_, _, item)| item)
            .collect();
        Ok(rows)
    }

    pub fn get_post_for_edit(&self, post_id: i64) -> Result<Option<EditablePost>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<EditablePost> = conn.query_row(
            "SELECT p.id, p.thread_id, t.title, t.slug, t.is_locked, COALESCE(p.is_hidden, 0), p.author_id, p.body_md
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
            params![post_id],
            |r| {
                Ok(EditablePost {
                    post_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    thread_title: r.get(2)?,
                    thread_slug: r.get(3)?,
                    thread_locked: r.get::<_, i64>(4)? == 1,
                    is_hidden: r.get::<_, i64>(5)? == 1,
                    author_id: r.get(6)?,
                    body_md: r.get(7)?,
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
        self.update_post_body_with_approval(post_id, actor_id, new_body_md, is_mod_edit, false)
    }

    pub fn update_post_body_with_approval(
        &self,
        post_id: i64,
        actor_id: i64,
        new_body_md: &str,
        is_mod_edit: bool,
        hold_pending: bool,
    ) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let row: rusqlite::Result<(i64, String, String, i64, i64)> = conn.query_row(
            "SELECT p.thread_id, t.slug, t.title, p.post_number, p.author_id
             FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
            params![post_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        );
        let (thread_id, slug, title, post_number, author_id) = match row {
            Ok(v) => v,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e),
        };
        let body_html = render_safe_markdown(new_body_md);
        let now = Utc::now().to_rfc3339();
        if hold_pending {
            conn.execute(
                "UPDATE posts SET body_md = ?1, body_html = ?2, edited_at = ?3, is_hidden = 1, pending_approval = 1 WHERE id = ?4",
                params![new_body_md, body_html, now, post_id],
            )?;
            if post_number == 1 {
                conn.execute(
                    "UPDATE threads SET pending_approval = 1 WHERE id = ?1",
                    params![thread_id],
                )?;
            }
            let reply_count: i64 = conn.query_row(
                "SELECT MAX(0, COUNT(*) - 1) FROM posts WHERE thread_id = ?1 AND deleted_at IS NULL AND pending_approval = 0",
                params![thread_id],
                |r| r.get(0),
            )?;
            conn.execute(
                "UPDATE threads SET reply_count = ?1 WHERE id = ?2",
                params![reply_count, thread_id],
            )?;
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
                 WHERE p.author_id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL AND p.pending_approval = 0 AND t.pending_approval = 0",
                params![author_id],
                |r| r.get(0),
            )?;
            conn.execute(
                "UPDATE users SET post_count = ?1 WHERE id = ?2",
                params![count, author_id],
            )?;
        } else {
            conn.execute(
                "UPDATE posts SET body_md = ?1, body_html = ?2, edited_at = ?3 WHERE id = ?4",
                params![new_body_md, body_html, now, post_id],
            )?;
        }
        // Refresh FTS rows for this thread so search reflects the edited text
        conn.execute(
            "DELETE FROM threads_fts WHERE thread_id = ?1",
            params![thread_id],
        )?;
        let thread_pending: i64 = conn.query_row(
            "SELECT COALESCE(pending_approval, 0) FROM threads WHERE id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        if thread_pending == 0 {
            let mut p_stmt = conn.prepare(
                "SELECT body_md FROM posts WHERE thread_id = ?1 AND deleted_at IS NULL AND is_hidden = 0 AND pending_approval = 0",
            )?;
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

fn extract_reply_target_usernames(body_md: &str) -> (HashSet<String>, HashSet<String>) {
    let mut mentions = HashSet::new();
    let mut quotes = HashSet::new();
    let bytes = body_md.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let prev_ok = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'-');
            if prev_ok {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric()
                        || bytes[end] == b'_'
                        || bytes[end] == b'-')
                {
                    end += 1;
                }
                let candidate = &body_md[start..end];
                if (3..=32).contains(&candidate.len()) {
                    mentions.insert(candidate.to_ascii_lowercase());
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }

    let lower = body_md.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find(" said:") {
        let prefix = rest[..pos].trim_end_matches(['*', ' ', '\t']);
        let name: String = prefix
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if (3..=32).contains(&name.len()) {
            quotes.insert(name);
        }
        rest = &rest[pos + " said:".len()..];
    }

    (mentions, quotes)
}

fn load_post_reactions(conn: &Connection, post_id: i64) -> Result<Vec<ReactionCount>> {
    let ui = UiText::new(&db_language(conn));
    let defs = [
        ("like", "like", ui.reaction_like),
        ("love", "love", ui.reaction_love),
        ("haha", "haha", ui.reaction_haha),
        ("wow", "wow", ui.reaction_wow),
        ("insight", "insight", ui.reaction_helpful),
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

pub struct SitemapCategory {
    pub id: i64,
    pub slug: String,
}

pub struct SitemapThread {
    pub id: i64,
    pub slug: String,
    pub last_post_at: String,
}

pub struct SitemapEntries {
    pub categories: Vec<SitemapCategory>,
    pub threads: Vec<SitemapThread>,
}

pub struct RssThreadEntry {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub category_name: String,
    pub author_name: String,
    pub created_at: String,
    pub summary: String,
}

impl Db {
    pub fn list_public_sitemap_entries(&self) -> Result<SitemapEntries> {
        let guest = Actor::default();
        let public_nodes = self.list_categories_for(guest)?;
        let mut categories = Vec::new();
        let mut public_ids = HashSet::new();
        for c in public_nodes {
            if c.is_forum() {
                public_ids.insert(c.id);
                categories.push(SitemapCategory {
                    id: c.id,
                    slug: c.slug,
                });
            }
        }

        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, slug, category_id, last_post_at
             FROM threads
             WHERE deleted_at IS NULL AND pending_approval = 0
             ORDER BY last_post_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut threads = Vec::new();
        for row in rows {
            let (id, slug, cat_id, last_post_at) = row?;
            if public_ids.contains(&cat_id) {
                threads.push(SitemapThread {
                    id,
                    slug,
                    last_post_at,
                });
            }
        }
        Ok(SitemapEntries {
            categories,
            threads,
        })
    }

    pub fn list_public_rss_threads(&self, limit: usize) -> Result<Vec<RssThreadEntry>> {
        self.list_public_rss_threads_in_categories(None, limit)
    }

    pub fn list_public_rss_threads_in_categories(
        &self,
        category_filter: Option<&HashSet<i64>>,
        limit: usize,
    ) -> Result<Vec<RssThreadEntry>> {
        let public_nodes = self.list_categories_for(Actor::default())?;
        let mut public_ids = HashSet::new();
        for c in public_nodes {
            if c.is_forum() && category_filter.is_none_or(|allowed| allowed.contains(&c.id)) {
                public_ids.insert(c.id);
            }
        }
        if public_ids.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT t.id, t.slug, t.title, t.category_id, c.name, u.username, t.created_at, p.body_md
             FROM threads t
             JOIN categories c ON c.id = t.category_id
             JOIN users u ON u.id = t.author_id
             JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
             WHERE t.deleted_at IS NULL
               AND t.pending_approval = 0
               AND p.deleted_at IS NULL
               AND p.is_hidden = 0
               AND p.pending_approval = 0
             ORDER BY t.created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut items = Vec::with_capacity(limit.min(50));
        for row in rows {
            let (id, slug, title, cat_id, category_name, author_name, created_at, body_md) = row?;
            if !public_ids.contains(&cat_id) {
                continue;
            }
            let rendered = crate::markdown::render_safe_markdown(&body_md);
            let clean = crate::markdown::schema_plain_text_from_html(&rendered);
            let summary_source = if clean.is_empty() {
                crate::markdown::plain_text(&body_md)
            } else {
                clean
            };
            let summary = crate::markdown::truncate_plain_text(&summary_source, 400);
            items.push(RssThreadEntry {
                id,
                slug,
                title,
                category_name,
                author_name,
                created_at,
                summary,
            });
            if items.len() >= limit {
                break;
            }
        }
        Ok(items)
    }
}
