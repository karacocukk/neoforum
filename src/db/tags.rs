use super::{record_audit_log, Db};
use chrono::Utc;
use rusqlite::{params, Result};
use std::collections::HashMap;

impl Db {
    pub fn tag_descriptions(&self) -> Result<HashMap<String, String>> {
        let conn = self.conn.lock().unwrap();
        let mut statement = conn
            .prepare("SELECT tag, description FROM tag_metadata WHERE TRIM(description) <> ''")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?.to_lowercase(),
                row.get::<_, String>(1)?,
            ))
        })?;
        rows.collect()
    }

    pub fn set_tag_description(&self, actor_id: i64, tag: &str, description: &str) -> Result<()> {
        let tag = tag.trim();
        let description = description.trim();
        let conn = self.conn.lock().unwrap();
        if description.is_empty() {
            conn.execute("DELETE FROM tag_metadata WHERE tag = ?1", params![tag])?;
        } else {
            conn.execute(
                "INSERT INTO tag_metadata (tag, description, updated_at, updated_by)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tag) DO UPDATE SET
                     description = excluded.description,
                     updated_at = excluded.updated_at,
                     updated_by = excluded.updated_by",
                params![tag, description, Utc::now().to_rfc3339(), actor_id],
            )?;
        }
        record_audit_log(&conn, actor_id, "update_tag_description", "tag", 0, tag)?;
        Ok(())
    }
}
