use super::{db_language, record_audit_log, Db, NodeInput};
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::collections::HashSet;

use crate::i18n::format_relative_time;
use crate::markdown::slugify;
use crate::models::{Category, ForumGroup, SubforumLink};
use crate::permissions::{normalize_view_access, normalize_write_access, Actor};

impl Db {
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
            "INSERT INTO categories (name, slug, description, icon, accent_color, sort_order, parent_id, node_type, display_in_list, allow_posting, view_access, post_access, reply_access, link_url, subnav_enabled, subnav_label, subnav_order)
             VALUES (?1, ?2, ?3, ?4, '#5273a3', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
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
                if node_type != "link" && input.subnav_enabled { 1 } else { 0 },
                if node_type != "link" { input.subnav_label.trim() } else { "" },
                input.subnav_order.max(0)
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
                 view_access = ?10, post_access = ?11, reply_access = ?12, link_url = ?13,
                 subnav_enabled = ?14, subnav_label = ?15, subnav_order = ?16
             WHERE id = ?17",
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
                if node_type != "link" && input.subnav_enabled {
                    1
                } else {
                    0
                },
                if node_type != "link" {
                    input.subnav_label.trim()
                } else {
                    ""
                },
                input.subnav_order.max(0),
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
                (SELECT COUNT(*) FROM threads t WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0) AS thread_count,
                (SELECT COUNT(*) FROM posts p JOIN threads t ON p.thread_id = t.id WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0 AND p.deleted_at IS NULL AND p.pending_approval = 0) AS post_count,
                (SELECT t.title FROM threads t WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0 ORDER BY t.last_post_at DESC LIMIT 1) AS latest_title,
                (SELECT t.slug || '.' || t.id FROM threads t WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0 ORDER BY t.last_post_at DESC LIMIT 1) AS latest_slug,
                (SELECT t.last_post_at FROM threads t WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0 ORDER BY t.last_post_at DESC LIMIT 1) AS latest_at,
                (SELECT u.username FROM threads t JOIN users u ON u.id = t.last_poster_id WHERE t.category_id = c.id AND t.deleted_at IS NULL AND t.pending_approval = 0 ORDER BY t.last_post_at DESC LIMIT 1) AS latest_user,
                COALESCE(c.subnav_enabled, 0), COALESCE(c.subnav_label, ''), COALESCE(c.subnav_order, 0)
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
                    subnav_enabled: row.get::<_, i64>(21)? != 0,
                    subnav_label: row.get(22)?,
                    subnav_order: row.get(23)?,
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
            is_forum_moderator: false,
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
            is_forum_moderator: false,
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
                "SELECT category_id FROM threads WHERE id = ?1 AND deleted_at IS NULL",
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
                "SELECT p.thread_id
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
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

    pub fn can_interact_with_post(&self, post_id: i64, actor: Actor) -> Result<bool> {
        let hidden: Option<bool> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT p.is_hidden
                 FROM posts p
                 JOIN threads t ON t.id = p.thread_id
                 WHERE p.id = ?1 AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
                params![post_id],
                |row| Ok(row.get::<_, i64>(0)? == 1),
            )
            .optional()?
        };
        let Some(hidden) = hidden else {
            return Ok(false);
        };
        if hidden && !actor.can_moderate() {
            let scoped_moderator = actor.is_forum_moderator
                && actor.user_id.is_some_and(|user_id| {
                    self.user_moderates_post(user_id, post_id).unwrap_or(false)
                });
            if !scoped_moderator {
                return Ok(false);
            }
        }
        self.can_view_post(post_id, actor)
    }

    pub fn get_category_by_slug(&self, slug: &str) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.slug == slug))
    }

    pub fn get_category_by_id(&self, id: i64) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.id == id))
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
