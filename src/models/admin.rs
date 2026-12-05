use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CustomNavigationLink {
    pub label: String,
    pub url: String,
    pub new_tab: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PrimaryNavigationSettings {
    pub trending: bool,
    pub forums: bool,
    pub latest: bool,
    pub unanswered: bool,
    pub top: bool,
    pub guides: bool,
    pub custom_links: Vec<CustomNavigationLink>,
}

impl Default for PrimaryNavigationSettings {
    fn default() -> Self {
        Self {
            trending: true,
            forums: true,
            latest: true,
            unanswered: true,
            top: true,
            guides: true,
            custom_links: Vec::new(),
        }
    }
}

/// Navigation choices for the in-page forum feed tabs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedNavigationSettings {
    pub trending: bool,
    pub forums: bool,
    pub latest: bool,
    pub unanswered: bool,
    pub top: bool,
    pub guides: bool,
}

impl Default for FeedNavigationSettings {
    fn default() -> Self {
        Self {
            trending: true,
            forums: true,
            latest: true,
            unanswered: true,
            top: true,
            guides: true,
        }
    }
}

/// Site-wide links shown in the dark header bar.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteNavigationSettings {
    pub home: bool,
    pub top: bool,
    pub guides: bool,
    pub custom_links: Vec<CustomNavigationLink>,
}

impl Default for SiteNavigationSettings {
    fn default() -> Self {
        Self {
            home: true,
            top: true,
            guides: true,
            custom_links: vec![
                CustomNavigationLink {
                    label: "NeoTiler".into(),
                    url: "https://getneotiler.com/".into(),
                    new_tab: true,
                },
                CustomNavigationLink {
                    label: "Blog".into(),
                    url: "https://getneotiler.com/blog".into(),
                    new_tab: true,
                },
            ],
        }
    }
}

impl CustomNavigationLink {
    pub fn validated(label: &str, url: &str, new_tab: bool) -> Option<Self> {
        let label = label.trim();
        let url = url.trim();
        let url_has_invalid_whitespace = url
            .chars()
            .any(|character| character.is_control() || character.is_whitespace());
        let safe_url = !url_has_invalid_whitespace
            && if url.starts_with("http://") || url.starts_with("https://") {
                reqwest::Url::parse(url).is_ok_and(|parsed| {
                    matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some()
                })
            } else {
                url.starts_with('/')
                    && !url.starts_with("//")
                    && !url.contains('\\')
                    && !url
                        .chars()
                        .any(|character| character.is_control() || character.is_whitespace())
            };
        (!label.is_empty()
            && label.chars().count() <= 60
            && !label.chars().any(char::is_control)
            && url.len() <= 500
            && safe_url)
            .then(|| Self {
                label: label.to_string(),
                url: url.to_string(),
                new_tab,
            })
    }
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
    pub navigation: FeedNavigationSettings,
    pub site_navigation: SiteNavigationSettings,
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
