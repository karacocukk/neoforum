use super::{record_audit_log, Db};
use chrono::Utc;
use rusqlite::{params, Result};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct TagMetadata {
    pub name: String,
    pub description: String,
    pub color: String,
}

impl Db {
    pub fn tag_metadata(&self) -> Result<HashMap<String, TagMetadata>> {
        let conn = self.conn.lock().unwrap();
        let mut statement = conn.prepare("SELECT tag, description, color FROM tag_metadata")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?.to_lowercase(),
                TagMetadata {
                    name: row.get(0)?,
                    description: row.get(1)?,
                    color: row.get(2)?,
                },
            ))
        })?;
        rows.collect()
    }

    pub fn list_tag_names(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut statement = conn.prepare(
            "SELECT MIN(name) AS name
             FROM (
                 SELECT tag AS name FROM tag_metadata
                 UNION
                 SELECT TRIM(prefix) AS name FROM threads
                 WHERE deleted_at IS NULL
                   AND prefix IS NOT NULL
                   AND TRIM(prefix) <> ''
                   AND LENGTH(TRIM(prefix)) <= 32
                 UNION
                 SELECT TRIM(tt.tag) AS name
                 FROM thread_tags tt
                 JOIN threads t ON t.id = tt.thread_id
                 WHERE t.deleted_at IS NULL
                   AND TRIM(tt.tag) <> ''
                   AND LENGTH(TRIM(tt.tag)) <= 32
             )
             WHERE TRIM(name) <> ''
             GROUP BY LOWER(TRIM(name))
             ORDER BY LOWER(TRIM(name)) ASC",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect()
    }

    pub fn tag_exists(&self, tag: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tag_metadata WHERE tag = ?1 COLLATE NOCASE)
                 OR EXISTS(SELECT 1 FROM thread_tags WHERE tag = ?1 COLLATE NOCASE)
                 OR EXISTS(SELECT 1 FROM threads WHERE prefix = ?1 COLLATE NOCASE)",
            params![tag],
            |row| row.get(0),
        )
    }

    fn upsert_metadata(
        conn: &rusqlite::Connection,
        tag: &str,
        description: &str,
        color: &str,
        actor_id: i64,
    ) -> Result<()> {
        conn.execute(
            "INSERT INTO tag_metadata (tag, description, color, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(tag) DO UPDATE SET
                 description = excluded.description,
                 color = excluded.color,
                 updated_at = excluded.updated_at,
                 updated_by = excluded.updated_by",
            params![tag, description, color, Utc::now().to_rfc3339(), actor_id],
        )?;
        Ok(())
    }

    pub fn set_tag_metadata(
        &self,
        actor_id: i64,
        tag: &str,
        description: &str,
        color: &str,
    ) -> Result<()> {
        let tag = tag.trim();
        let conn = self.conn.lock().unwrap();
        Self::upsert_metadata(&conn, tag, description.trim(), color.trim(), actor_id)?;
        record_audit_log(&conn, actor_id, "update_tag_metadata", "tag", 0, tag)?;
        Ok(())
    }

    pub fn rename_tag(
        &self,
        actor_id: i64,
        old_tag: &str,
        new_tag: &str,
        description: &str,
        color: &str,
    ) -> Result<()> {
        let old_tag = old_tag.trim();
        let new_tag = new_tag.trim();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE thread_tags SET tag = ?1 WHERE tag = ?2 COLLATE NOCASE",
            params![new_tag, old_tag],
        )?;
        tx.execute(
            "UPDATE threads SET prefix = ?1 WHERE prefix = ?2 COLLATE NOCASE",
            params![new_tag, old_tag],
        )?;
        tx.execute(
            "DELETE FROM tag_metadata WHERE tag = ?1 COLLATE NOCASE",
            params![old_tag],
        )?;
        Self::upsert_metadata(&tx, new_tag, description.trim(), color.trim(), actor_id)?;
        record_audit_log(
            &tx,
            actor_id,
            "rename_tag",
            "tag",
            0,
            &format!("{old_tag} → {new_tag}"),
        )?;
        tx.commit()
    }

    pub fn delete_tag(&self, actor_id: i64, tag: &str) -> Result<()> {
        let tag = tag.trim();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM thread_tags WHERE tag = ?1 COLLATE NOCASE",
            params![tag],
        )?;
        tx.execute(
            "UPDATE threads SET prefix = NULL WHERE prefix = ?1 COLLATE NOCASE",
            params![tag],
        )?;
        tx.execute(
            "DELETE FROM tag_metadata WHERE tag = ?1 COLLATE NOCASE",
            params![tag],
        )?;
        record_audit_log(&tx, actor_id, "delete_tag", "tag", 0, tag)?;
        tx.commit()
    }
}
