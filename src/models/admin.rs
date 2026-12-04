use serde::Serialize;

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
    pub is_muted: bool,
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
    pub homepage_title: String,
    pub homepage_content: String,
    pub language: String,
    pub registration_open: bool,
    pub announcement_text: String,
    pub announcement_style: String,
    pub new_account_cooldown_mins: i64,
    pub analytics_ga_id: String,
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
