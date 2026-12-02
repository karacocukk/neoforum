use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct SubforumLink {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub is_link: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub node_type: String,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub icon: String,
    pub accent_color: String,
    pub sort_order: i64,
    pub display_in_list: bool,
    pub allow_posting: bool,
    pub view_access: String,
    pub post_access: String,
    pub reply_access: String,
    pub link_url: String,
    pub depth: usize,
    pub subforums: Vec<SubforumLink>,
    pub thread_count: i64,
    pub post_count: i64,
    pub latest_thread_title: Option<String>,
    pub latest_thread_url: Option<String>,
    pub latest_post_ago: Option<String>,
    pub latest_poster_name: Option<String>,
}

impl Category {
    pub fn url(&self) -> String {
        if self.node_type == "link" && !self.link_url.is_empty() {
            self.link_url.clone()
        } else {
            format!("/forums/{}.{}/", self.slug, self.id)
        }
    }

    pub fn is_category(&self) -> bool {
        self.node_type == "category"
    }

    pub fn is_forum(&self) -> bool {
        self.node_type == "forum"
    }

    pub fn is_link(&self) -> bool {
        self.node_type == "link"
    }

    pub fn has_parent(&self, id: &i64) -> bool {
        self.parent_id == Some(*id)
    }

    pub fn is_restricted_post(&self) -> bool {
        self.is_forum() && self.post_access != "members"
    }

    pub fn is_restricted_reply(&self) -> bool {
        self.is_forum() && self.reply_access != "members"
    }

    pub fn option_label(&self) -> String {
        if self.depth == 0 {
            self.name.clone()
        } else {
            format!("{}↳ {}", "  ".repeat(self.depth), self.name)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ForumGroup {
    pub category: Option<Category>,
    pub forums: Vec<Category>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub prefix: Option<String>,
    pub prefix_color: String,
    pub category_id: i64,
    pub category_name: String,
    pub category_slug: String,
    pub category_icon: String,
    pub category_color: String,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: String,
    pub last_poster_name: String,
    pub last_poster_initials: String,
    pub last_poster_color: String,
    pub reply_count: i64,
    pub view_count: i64,
    pub reaction_count: i64,
    pub created_ago: String,
    pub last_post_ago: String,
    pub is_pinned: bool,
    pub is_locked: bool,
    pub is_wiki: bool,
    pub needs_reply_slot: bool,
    pub trending_rank: Option<usize>,
    pub trending_score: f64,
}

impl ThreadSummary {
    pub fn url(&self) -> String {
        format!("/threads/{}.{}/", self.slug, self.id)
    }

    pub fn category_url(&self) -> String {
        format!("/forums/{}.{}/", self.category_slug, self.category_id)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadDetail {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub prefix: Option<String>,
    pub prefix_color: String,
    pub category_id: i64,
    pub category_name: String,
    pub category_slug: String,
    pub author_name: String,
    pub view_count: i64,
    pub reply_count: i64,
    pub is_pinned: bool,
    pub is_locked: bool,
    pub is_wiki: bool,
    pub created_display: String,
    pub last_post_id: i64,
}

impl ThreadDetail {
    pub fn url(&self) -> String {
        format!("/threads/{}.{}/", self.slug, self.id)
    }

    pub fn category_url(&self) -> String {
        format!("/forums/{}.{}/", self.category_slug, self.category_id)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ReactionCount {
    pub kind: String,
    pub emoji: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostView {
    pub id: i64,
    pub thread_id: i64,
    pub post_number: i64,
    pub author_id: i64,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: String,
    pub author_role: String,
    pub author_signature: Option<String>,
    pub author_joined: String,
    pub author_posts: i64,
    pub is_op: bool,
    pub body_html: String,
    pub quote_text: String,
    pub created_ago: String,
    pub created_exact: String,
    pub edited_ago: Option<String>,
    pub is_recent: bool,
    pub is_bookmarked: bool,
    pub can_edit: bool,
    pub total_reactions: i64,
    pub reaction_summary: String,
    pub reactions: Vec<ReactionCount>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadPreview {
    pub id: i64,
    pub title: String,
    pub author_name: String,
    pub category_name: String,
    pub snippet: String,
    pub reply_count: i64,
    pub view_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub thread_id: i64,
    pub title: String,
    pub slug: String,
    pub category_name: String,
    pub snippet: String,
    pub reply_count: i64,
}

impl SearchHit {
    pub fn url(&self) -> String {
        format!("/threads/{}.{}/", self.slug, self.thread_id)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ForumStats {
    pub total_threads: i64,
    pub total_posts: i64,
    pub total_users: i64,
    pub unanswered_threads: i64,
    pub site_tagline: String,
    pub announcement_text: String,
    pub announcement_style: String,
}

#[derive(Debug, Deserialize)]
pub struct NewThreadForm {
    pub category_id: i64,
    pub prefix: Option<String>,
    pub title: String,
    pub body: String,
    pub is_wiki: Option<String>,
    pub csrf_token: String,
}

#[derive(Debug, Deserialize)]
pub struct NewReplyForm {
    pub body: String,
    pub csrf_token: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditLogEntry {
    pub id: i64,
    pub actor_name: String,
    pub action: String,
    pub target_type: String,
    pub target_id: i64,
    pub details: String,
    pub created_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserProfile {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub initials: String,
    pub avatar_color: String,
    pub avatar_url: String,
    pub bio: String,
    pub location: String,
    pub website: String,
    pub role_label: String,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_banned: bool,
    pub email_verified: bool,
    pub signature: Option<String>,
    pub joined_display: String,
    pub post_count: i64,
    pub thread_count: i64,
    pub active_sessions: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditablePost {
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub thread_slug: String,
    pub thread_locked: bool,
    pub author_id: i64,
    pub body_md: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminMemberRow {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub initials: String,
    pub avatar_color: String,
    pub role_label: String,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_banned: bool,
    pub email_verified: bool,
    pub post_count: i64,
    pub active_sessions: i64,
    pub joined_display: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForumExtendedSettings {
    pub forum_name: String,
    pub logo_url: String,
    pub tagline: String,
    pub language: String,
    pub registration_open: bool,
    pub announcement_text: String,
    pub announcement_style: String,
    pub new_account_cooldown_mins: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminDashboardMetrics {
    pub total_users: i64,
    pub new_users_7d: i64,
    pub total_threads: i64,
    pub new_threads_7d: i64,
    pub total_posts: i64,
    pub total_categories: i64,
    pub open_reports: i64,
    pub banned_users: i64,
    pub active_sessions: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminSystemInfo {
    pub integrity: String,
    pub journal_mode: String,
    pub schema_version: i64,
    pub db_size_display: String,
    pub active_sessions: i64,
    pub expired_sessions: i64,
    pub cookie_secure: bool,
    pub trust_proxy: bool,
    pub bind_addr: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfilePostSummary {
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub thread_slug: String,
    pub post_number: i64,
    pub snippet: String,
    pub created_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BookmarkItem {
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub author_name: String,
    pub snippet: String,
    pub saved_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportItem {
    pub id: i64,
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub post_author: String,
    pub post_author_id: i64,
    pub reporter_name: String,
    pub snippet: String,
    pub status: String,
    pub created_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageLink {
    pub number: usize,
    pub url: String,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pagination {
    pub current_page: usize,
    pub total_pages: usize,
    pub total_items: usize,
    pub base_url: String,
    pub query_extra: String,
}

impl Pagination {
    pub fn build(
        requested_page: Option<usize>,
        total_items: usize,
        per_page: usize,
        base_url: impl Into<String>,
        query_extra: impl Into<String>,
    ) -> Self {
        let per_page = per_page.max(1);
        let total_pages = total_items.div_ceil(per_page).max(1);
        let current_page = requested_page.unwrap_or(1).clamp(1, total_pages);
        Self {
            current_page,
            total_pages,
            total_items,
            base_url: base_url.into(),
            query_extra: query_extra.into(),
        }
    }

    pub fn offset(&self, per_page: usize) -> usize {
        (self.current_page - 1) * per_page
    }

    pub fn has_pages(&self) -> bool {
        self.total_pages > 1
    }

    pub fn has_prev(&self) -> bool {
        self.current_page > 1
    }

    pub fn has_next(&self) -> bool {
        self.current_page < self.total_pages
    }

    pub fn page_url(&self, page: usize) -> String {
        let mut params = Vec::new();
        if !self.query_extra.is_empty() {
            params.push(self.query_extra.clone());
        }
        if page > 1 {
            params.push(format!("page={page}"));
        }
        if params.is_empty() {
            self.base_url.clone()
        } else {
            format!("{}?{}", self.base_url, params.join("&"))
        }
    }

    pub fn prev_url(&self) -> String {
        self.page_url(self.current_page.saturating_sub(1).max(1))
    }

    pub fn next_url(&self) -> String {
        self.page_url((self.current_page + 1).min(self.total_pages))
    }

    pub fn page_links(&self) -> Vec<PageLink> {
        let start = self.current_page.saturating_sub(2).max(1);
        let end = (self.current_page + 2).min(self.total_pages);
        (start..=end)
            .map(|n| PageLink {
                number: n,
                url: self.page_url(n),
                is_current: n == self.current_page,
            })
            .collect()
    }
}

#[derive(Debug, Deserialize)]
pub struct ReactForm {
    pub kind: String,
}

#[cfg(test)]
mod tests {
    use super::Pagination;

    #[test]
    fn computes_pagination_bounds_and_urls() {
        let p = Pagination::build(Some(99), 52, 25, "/forums/rust.1/", "");
        assert_eq!(p.total_pages, 3);
        assert_eq!(p.current_page, 3);
        assert!(p.has_pages());
        assert!(p.has_prev());
        assert!(!p.has_next());
        assert_eq!(p.page_url(1), "/forums/rust.1/");
        assert_eq!(p.page_url(2), "/forums/rust.1/?page=2");

        let sorted = Pagination::build(Some(2), 45, 20, "/threads/test.5/", "view=reaction_score");
        assert_eq!(sorted.page_url(1), "/threads/test.5/?view=reaction_score");
        assert_eq!(
            sorted.page_url(2),
            "/threads/test.5/?view=reaction_score&page=2"
        );
    }
}
