use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub icon: String,
    pub accent_color: String,
    pub thread_count: i64,
    pub post_count: i64,
    pub latest_thread_title: Option<String>,
    pub latest_thread_url: Option<String>,
    pub latest_post_ago: Option<String>,
    pub latest_poster_name: Option<String>,
}

impl Category {
    pub fn url(&self) -> String {
        format!("/forums/{}.{}/", self.slug, self.id)
    }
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
    pub is_recent: bool,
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
}

#[derive(Debug, Deserialize)]
pub struct NewThreadForm {
    pub category_id: i64,
    pub prefix: Option<String>,
    pub author_name: String,
    pub title: String,
    pub body: String,
    pub is_wiki: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NewReplyForm {
    pub author_name: String,
    pub body: String,
}

#[derive(Debug, Deserialize)]
pub struct ReactForm {
    pub kind: String,
}
