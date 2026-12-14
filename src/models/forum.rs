use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct SubforumLink {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub is_link: bool,
}

impl SubforumLink {
    pub fn href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.url)
    }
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
    pub subnav_enabled: bool,
    pub subnav_label: String,
    pub subnav_order: i64,
    pub depth: usize,
    pub subforums: Vec<SubforumLink>,
    pub thread_count: i64,
    pub post_count: i64,
    pub latest_thread_title: Option<String>,
    pub latest_thread_url: Option<String>,
    pub latest_post_ago: Option<String>,
    pub latest_poster_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubnavShortcut {
    pub id: i64,
    pub label: String,
    pub url: String,
}

impl Category {
    pub fn url(&self) -> String {
        if self.node_type == "link" && !self.link_url.is_empty() {
            self.link_url.clone()
        } else {
            format!("/forums/{}.{}/", self.slug, self.id)
        }
    }

    pub fn href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.url())
    }

    pub fn latest_thread_href(&self, base_path: &str) -> Option<String> {
        self.latest_thread_url
            .as_deref()
            .map(|u| crate::prefix_url(base_path, u))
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

pub fn encode_tag_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub fn classify_prefix_tone(prefix: &str) -> &'static str {
    let lower = prefix.trim().to_ascii_lowercase();
    if [
        "guide", "tutorial", "how-to", "howto", "tip", "wiki", "rehber", "ipucu",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return "teal";
    }
    if [
        "deal", "sale", "promo", "discount", "offer", "fırsat", "firsat", "indirim",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return "amber";
    }
    if [
        "bug", "fix", "issue", "error", "help", "solved", "hata", "çözüm", "cozum", "yardım",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return "rose";
    }
    if [
        "release",
        "launch",
        "showcase",
        "official",
        "news",
        "announcement",
        "update",
        "duyuru",
        "sürüm",
        "surum",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return "indigo";
    }
    let hash = lower
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    match hash % 3 {
        0 => "slate",
        1 => "indigo",
        _ => "sky",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub prefix: Option<String>,
    pub prefix_color: String,
    pub tags: Vec<String>,
    pub category_id: i64,
    pub category_name: String,
    pub category_slug: String,
    pub category_icon: String,
    pub category_color: String,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: String,
    pub author_avatar_url: String,
    pub last_poster_name: String,
    pub last_poster_initials: String,
    pub last_poster_color: String,
    pub last_poster_avatar_url: String,
    pub reply_count: i64,
    pub view_count: i64,
    pub reaction_count: i64,
    pub created_ago: String,
    pub last_post_ago: String,
    pub is_pinned: bool,
    pub is_locked: bool,
    pub is_wiki: bool,
    pub accepted_post_id: Option<i64>,
    pub needs_reply_slot: bool,
    pub trending_rank: Option<usize>,
    pub trending_score: f64,
    pub is_unread: bool,
}

impl ThreadSummary {
    pub fn is_solved(&self) -> bool {
        self.accepted_post_id.is_some()
    }
    pub fn url(&self) -> String {
        format!("/threads/{}.{}/", self.slug, self.id)
    }

    pub fn href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.url())
    }

    pub fn category_url(&self) -> String {
        format!("/forums/{}.{}/", self.category_slug, self.category_id)
    }

    pub fn category_href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.category_url())
    }

    pub fn author_avatar_href(&self, base_path: &str) -> String {
        if self.author_avatar_url.starts_with('/') {
            crate::prefix_url(base_path, &self.author_avatar_url)
        } else {
            self.author_avatar_url.clone()
        }
    }

    pub fn last_poster_avatar_href(&self, base_path: &str) -> String {
        if self.last_poster_avatar_url.starts_with('/') {
            crate::prefix_url(base_path, &self.last_poster_avatar_url)
        } else {
            self.last_poster_avatar_url.clone()
        }
    }

    pub fn prefix_tone(&self) -> &'static str {
        self.prefix
            .as_deref()
            .map(classify_prefix_tone)
            .unwrap_or("slate")
    }

    pub fn tag_tone(&self, tag: &str) -> &'static str {
        classify_prefix_tone(tag)
    }

    pub fn tag_href(&self, base_path: &str, tag: &str) -> String {
        crate::prefix_url(
            base_path,
            &format!("/tags?tag={}", encode_tag_component(tag)),
        )
    }

    /// Only an explicitly assigned/imported legacy prefix stays in the classic
    /// position before the title. Composer tags rendered for new threads stay
    /// in the thread meta row until a moderator assigns a prefix.
    pub fn primary_tag(&self) -> Option<&str> {
        self.prefix.as_deref()
    }

    pub fn extra_tags(&self) -> Vec<&str> {
        let primary = self.primary_tag();
        self.tags
            .iter()
            .filter(|tag| Some(tag.as_str()) != primary)
            .map(String::as_str)
            .collect()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadDetail {
    pub id: i64,
    pub title: String,
    pub slug: String,
    pub prefix: Option<String>,
    pub prefix_color: String,
    pub tags: Vec<String>,
    pub category_id: i64,
    pub category_name: String,
    pub category_slug: String,
    pub author_id: i64,
    pub author_name: String,
    pub view_count: i64,
    pub reply_count: i64,
    pub reaction_count: i64,
    pub is_pinned: bool,
    pub is_locked: bool,
    pub is_wiki: bool,
    pub accepted_post_id: Option<i64>,
    pub created_display: String,
    pub created_at_raw: String,
    pub last_post_id: i64,
}

impl ThreadDetail {
    pub fn is_solved(&self) -> bool {
        self.accepted_post_id.is_some()
    }
    pub fn url(&self) -> String {
        format!("/threads/{}.{}/", self.slug, self.id)
    }

    pub fn href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.url())
    }

    pub fn category_url(&self) -> String {
        format!("/forums/{}.{}/", self.category_slug, self.category_id)
    }

    pub fn category_href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.category_url())
    }

    pub fn prefix_tone(&self) -> &'static str {
        self.prefix
            .as_deref()
            .map(classify_prefix_tone)
            .unwrap_or("slate")
    }

    pub fn tag_tone(&self, tag: &str) -> &'static str {
        classify_prefix_tone(tag)
    }

    pub fn tag_href(&self, base_path: &str, tag: &str) -> String {
        crate::prefix_url(
            base_path,
            &format!("/tags?tag={}", encode_tag_component(tag)),
        )
    }

    /// Only an explicitly assigned/imported legacy prefix stays in the classic
    /// position before the title. Composer tags rendered for new threads stay
    /// in the thread meta row until a moderator assigns a prefix.
    pub fn primary_tag(&self) -> Option<&str> {
        self.prefix.as_deref()
    }

    pub fn extra_tags(&self) -> Vec<&str> {
        let primary = self.primary_tag();
        self.tags
            .iter()
            .filter(|tag| Some(tag.as_str()) != primary)
            .map(String::as_str)
            .collect()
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
    pub author_avatar_url: String,
    pub author_role: String,
    pub author_signature: Option<String>,
    pub author_joined: String,
    pub author_posts: i64,
    pub is_op: bool,
    pub is_first_post: bool,
    pub body_html: String,
    pub quote_text: String,
    pub created_ago: String,
    pub created_exact: String,
    pub created_at_raw: String,
    pub edited_at_raw: Option<String>,
    pub body_text: String,
    pub is_hidden: bool,
    pub edited_ago: Option<String>,
    pub is_recent: bool,
    pub is_bookmarked: bool,
    pub is_reported: bool,
    pub can_edit: bool,
    pub is_accepted_answer: bool,
    pub can_mark_solution: bool,
    pub total_reactions: i64,
    pub reaction_summary: String,
    pub reactions: Vec<ReactionCount>,
}

impl PostView {
    pub fn author_avatar_href(&self, base_path: &str) -> String {
        if self.author_avatar_url.starts_with('/') {
            crate::prefix_url(base_path, &self.author_avatar_url)
        } else {
            self.author_avatar_url.clone()
        }
    }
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

    pub fn href(&self, base_path: &str) -> String {
        crate::prefix_url(base_path, &self.url())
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
    pub analytics_ga_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditablePost {
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub thread_slug: String,
    pub thread_locked: bool,
    pub is_hidden: bool,
    pub author_id: i64,
    pub body_md: String,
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
pub struct NotificationItem {
    pub id: i64,
    pub kind: String,
    pub actor_name: String,
    pub thread_id: i64,
    pub thread_title: String,
    pub post_id: i64,
    pub created_at: String,
    pub is_read: bool,
}

#[derive(Debug, Deserialize)]
pub struct NewThreadForm {
    pub category_id: i64,
    pub prefix: Option<String>,
    pub tags: Option<String>,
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

#[derive(Debug, Deserialize)]
pub struct ReactForm {
    pub kind: String,
}
