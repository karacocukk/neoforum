use super::Db;
use chrono::Utc;
use rusqlite::{params, OptionalExtension, Result};

impl Db {
    pub fn mark_thread_read(&self, user_id: i64, thread_id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("INSERT INTO thread_read_state(user_id,thread_id,read_at) VALUES(?1,?2,?3) ON CONFLICT(user_id,thread_id) DO UPDATE SET read_at=excluded.read_at", params![user_id,thread_id,Utc::now().to_rfc3339()])?;
        Ok(())
    }

    pub fn unread_thread_ids(
        &self,
        user_id: i64,
        actor: crate::permissions::Actor,
    ) -> Result<std::collections::HashSet<i64>> {
        let visible_cats = self.visible_category_ids_for(actor)?;
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT t.id, t.category_id
             FROM threads t
             LEFT JOIN thread_read_state r ON r.thread_id=t.id AND r.user_id=?1
             WHERE t.deleted_at IS NULL
               AND t.last_post_at>COALESCE(r.read_at,'')
               AND t.last_poster_id<>?1",
        )?;
        let unread = stmt
            .query_map(params![user_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, cat_id)| visible_cats.contains(cat_id))
            .map(|(id, _)| id)
            .collect();
        Ok(unread)
    }

    pub fn get_reply_draft(&self, user_id: i64, thread_id: i64) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT body_md FROM user_drafts WHERE user_id=?1 AND thread_id=?2",
            params![user_id, thread_id],
            |r| r.get(0),
        )
        .optional()
    }

    pub fn save_reply_draft(&self, user_id: i64, thread_id: i64, body: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("INSERT INTO user_drafts(user_id,thread_id,body_md,updated_at) VALUES(?1,?2,?3,?4) ON CONFLICT(user_id,thread_id) DO UPDATE SET body_md=excluded.body_md,updated_at=excluded.updated_at", params![user_id,thread_id,body, Utc::now().to_rfc3339()])?;
        Ok(())
    }

    pub fn delete_reply_draft(&self, user_id: i64, thread_id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM user_drafts WHERE user_id=?1 AND thread_id=?2",
            params![user_id, thread_id],
        )?;
        Ok(())
    }

    pub fn is_thread_followed(&self, user_id: i64, thread_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM thread_follows WHERE user_id=?1 AND thread_id=?2)",
            params![user_id, thread_id],
            |r| r.get(0),
        )
    }

    pub fn list_notifications(
        &self,
        user_id: i64,
        actor: crate::permissions::Actor,
    ) -> Result<Vec<crate::models::NotificationItem>> {
        let visible_cats = self.visible_category_ids_for(actor)?;
        let can_see_hidden = actor.can_moderate();
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT n.id, n.kind, a.username, n.thread_id, t.title, n.post_id, n.created_at, n.read_at, t.category_id,
                    COALESCE((SELECT p.is_hidden FROM posts p WHERE p.id = n.post_id), 0)
             FROM user_notifications n
             JOIN users a ON a.id=n.actor_id JOIN threads t ON t.id=n.thread_id
             WHERE n.user_id=?1
               AND t.deleted_at IS NULL
               AND (n.post_id IS NULL OR EXISTS (SELECT 1 FROM posts p WHERE p.id=n.post_id AND p.deleted_at IS NULL))
             ORDER BY n.id DESC LIMIT 100",
        )?;
        let notifications = stmt
            .query_map(params![user_id], |r| {
                let cat_id: i64 = r.get(8)?;
                let is_hidden = r.get::<_, i64>(9)? == 1;
                Ok((
                    cat_id,
                    is_hidden,
                    crate::models::NotificationItem {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        actor_name: r.get(2)?,
                        thread_id: r.get(3)?,
                        thread_title: r.get(4)?,
                        post_id: r.get(5)?,
                        created_at: r.get(6)?,
                        is_read: r.get::<_, Option<String>>(7)?.is_some(),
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
        Ok(notifications)
    }

    pub fn unread_notification_count(
        &self,
        user_id: i64,
        actor: crate::permissions::Actor,
    ) -> Result<i64> {
        let visible_cats = self.visible_category_ids_for(actor)?;
        let can_see_hidden = actor.can_moderate();
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT t.category_id, COALESCE((SELECT p.is_hidden FROM posts p WHERE p.id = n.post_id), 0)
             FROM user_notifications n
             JOIN threads t ON t.id = n.thread_id
             WHERE n.user_id=?1
               AND n.read_at IS NULL
               AND t.deleted_at IS NULL
               AND (n.post_id IS NULL OR EXISTS (SELECT 1 FROM posts p WHERE p.id=n.post_id AND p.deleted_at IS NULL))",
        )?;
        let count = stmt
            .query_map(params![user_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? == 1))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(cat_id, is_hidden)| {
                visible_cats.contains(cat_id) && (can_see_hidden || !is_hidden)
            })
            .count();
        Ok(count as i64)
    }

    pub fn mark_notifications_read(&self, user_id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE user_notifications SET read_at=?1 WHERE user_id=?2 AND read_at IS NULL",
            params![Utc::now().to_rfc3339(), user_id],
        )?;
        Ok(())
    }

    pub fn mark_forums_read(&self, user_id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute("INSERT INTO forum_read_state(user_id,read_at) VALUES(?1,?2) ON CONFLICT(user_id) DO UPDATE SET read_at=excluded.read_at", params![user_id,&now])?;
        conn.execute("INSERT INTO thread_read_state(user_id,thread_id,read_at) SELECT ?1,id,?2 FROM threads WHERE deleted_at IS NULL ON CONFLICT(user_id,thread_id) DO UPDATE SET read_at=excluded.read_at", params![user_id,&now])?;
        conn.execute(
            "UPDATE user_notifications SET read_at=?1 WHERE user_id=?2 AND read_at IS NULL",
            params![now, user_id],
        )?;
        Ok(())
    }

    pub fn open_notification(&self, user_id: i64, notification_id: i64) -> Result<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT post_id FROM user_notifications WHERE id=?1 AND user_id=?2",
            params![notification_id, user_id],
            |r| r.get(0),
        )
        .optional()
    }

    pub fn mark_notification_read(
        &self,
        user_id: i64,
        notification_id: i64,
    ) -> Result<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        let post_id: Option<i64> = conn
            .query_row(
                "SELECT post_id FROM user_notifications WHERE id=?1 AND user_id=?2",
                params![notification_id, user_id],
                |r| r.get(0),
            )
            .optional()?;
        if post_id.is_some() {
            conn.execute(
                "UPDATE user_notifications SET read_at=?1 WHERE id=?2 AND user_id=?3",
                params![Utc::now().to_rfc3339(), notification_id, user_id],
            )?;
        }
        Ok(post_id)
    }

    pub fn toggle_thread_follow(&self, user_id: i64, thread_id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM threads WHERE id=?1 AND deleted_at IS NULL)",
            params![thread_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Ok(false);
        }
        let removed = conn.execute(
            "DELETE FROM thread_follows WHERE user_id=?1 AND thread_id=?2",
            params![user_id, thread_id],
        )?;
        if removed == 0 {
            conn.execute(
                "INSERT INTO thread_follows(user_id,thread_id,created_at) VALUES(?1,?2,?3)",
                params![user_id, thread_id, Utc::now().to_rfc3339()],
            )?;
        }
        Ok(removed == 0)
    }

    pub fn list_followed_threads(
        &self,
        user_id: i64,
        actor: crate::permissions::Actor,
    ) -> Result<Vec<crate::models::ThreadSummary>> {
        let visible = self.visible_category_ids_for(actor)?;
        let followed_ids = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT thread_id FROM thread_follows WHERE user_id=?1 ORDER BY created_at DESC",
            )?;
            let rows = stmt
                .query_map(params![user_id], |r| r.get::<_, i64>(0))?
                .collect::<Result<Vec<_>>>()?;
            rows
        };
        let all = self.fetch_all_thread_summaries(None)?;
        Ok(all
            .into_iter()
            .filter(|t| followed_ids.contains(&t.id) && visible.contains(&t.category_id))
            .collect())
    }
}
