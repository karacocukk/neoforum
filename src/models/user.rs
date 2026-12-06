use serde::Serialize;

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
    pub email_followed_replies: bool,
    pub signature: Option<String>,
    pub joined_at_raw: String,
    pub joined_display: String,
    pub post_count: i64,
    pub thread_count: i64,
    pub reaction_count: i64,
    pub active_sessions: i64,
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
