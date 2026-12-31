use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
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
            custom_links: Vec::new(),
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

#[derive(Debug, Clone, Serialize, Default)]
pub struct SocialLinks {
    pub website: String,
    pub x: String,
    pub facebook: String,
    pub linkedin: String,
    pub youtube: String,
    pub github: String,
    pub discord: String,
}

impl SocialLinks {
    pub fn validated_url(raw: &str) -> Option<String> {
        let value = raw.trim();
        if value.is_empty() {
            return Some(String::new());
        }
        if value.len() > 500
            || value
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return None;
        }

        let parsed = reqwest::Url::parse(value).ok()?;
        (matches!(parsed.scheme(), "http" | "https")
            && parsed.host_str().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none())
        .then(|| value.to_string())
    }

    pub fn validate(&self) -> Option<Self> {
        Some(Self {
            website: Self::validated_url(&self.website)?,
            x: Self::validated_url(&self.x)?,
            facebook: Self::validated_url(&self.facebook)?,
            linkedin: Self::validated_url(&self.linkedin)?,
            youtube: Self::validated_url(&self.youtube)?,
            github: Self::validated_url(&self.github)?,
            discord: Self::validated_url(&self.discord)?,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnstileSettings {
    pub site_key: String,
    #[serde(skip_serializing)]
    pub secret_key: String,
}

impl TurnstileSettings {
    pub fn is_enabled(&self) -> bool {
        !self.site_key.trim().is_empty() && !self.secret_key.trim().is_empty()
    }

    pub fn with_env_fallback(mut self) -> Self {
        if self.site_key.trim().is_empty() {
            self.site_key = std::env::var("NEOFORUM_TURNSTILE_SITE_KEY").unwrap_or_default();
        }
        if self.secret_key.trim().is_empty() {
            self.secret_key = std::env::var("NEOFORUM_TURNSTILE_SECRET_KEY").unwrap_or_default();
        }
        self
    }

    pub fn valid_key(value: &str) -> bool {
        value.len() <= 512
            && !value
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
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
pub struct ForumModeratorTarget {
    pub id: i64,
    pub username: String,
    pub initials: String,
    pub avatar_color: String,
    pub role_label: String,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_banned: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForumModeratorOption {
    pub id: i64,
    pub label: String,
    pub selected: bool,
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
    pub forum_scope_count: i64,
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
    pub site_navigation_custom_links_configured: bool,
    pub social_links: SocialLinks,
    pub turnstile: TurnstileSettings,
    pub stopforumspam_enabled: bool,
    pub link_approval_enabled: bool,
    pub upload_max_kb: i64,
    pub upload_webp_enabled: bool,
    pub upload_max_dimension: i64,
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
    pub pending_approvals: i64,
    pub banned_users: i64,
    pub active_sessions: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdminSystemInfo {
    pub integrity: String,
    pub journal_mode: String,
    pub schema_version: i64,
    pub db_size_display: String,
    pub uploads_count: usize,
    pub uploads_size_display: String,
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

#[derive(Debug, Clone, Serialize)]
pub struct PendingPostItem {
    pub post_id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub thread_slug: String,
    pub category_name: String,
    pub is_first_post: bool,
    pub author_id: i64,
    pub author_name: String,
    pub snippet: String,
    pub created_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrashedThreadItem {
    pub id: i64,
    pub title: String,
    pub category_name: String,
    pub author_name: String,
    pub deleted_by_name: String,
    pub reply_count: i64,
    pub deleted_ago: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrashedPostItem {
    pub id: i64,
    pub thread_id: i64,
    pub thread_title: String,
    pub thread_deleted: bool,
    pub post_number: i64,
    pub author_name: String,
    pub deleted_by_name: String,
    pub snippet: String,
    pub deleted_ago: String,
}

#[cfg(test)]
mod tests {
    use super::{SocialLinks, TurnstileSettings};

    #[test]
    fn validates_optional_social_links_as_http_or_https_urls() {
        let links = SocialLinks {
            website: " https://example.com/community ".into(),
            x: "http://x.example/@forum".into(),
            facebook: "https://facebook.com/example".into(),
            linkedin: "https://linkedin.com/company/example".into(),
            youtube: String::new(),
            github: "https://github.com/example".into(),
            discord: "https://discord.gg/example".into(),
        }
        .validate()
        .expect("safe social links should validate");

        assert_eq!(links.website, "https://example.com/community");
        assert_eq!(links.x, "http://x.example/@forum");
        assert!(links.youtube.is_empty());
        assert_eq!(links.github, "https://github.com/example");
    }

    #[test]
    fn rejects_unsafe_or_malformed_social_links() {
        for value in [
            "javascript:alert(1)",
            "data:text/html,unsafe",
            "ftp://example.com",
            "//example.com/path",
            "https://user:password@example.com",
            "https://example.com/with space",
            "https://",
        ] {
            assert!(
                SocialLinks::validated_url(value).is_none(),
                "unexpectedly accepted {value:?}"
            );
        }
    }

    #[test]
    fn turnstile_requires_both_keys_and_rejects_unsafe_key_values() {
        let mut settings = TurnstileSettings {
            site_key: "site-key".into(),
            secret_key: String::new(),
        };
        assert!(!settings.is_enabled());
        settings.secret_key = "secret-key".into();
        assert!(settings.is_enabled());
        assert!(TurnstileSettings::valid_key(&settings.site_key));
        assert!(!TurnstileSettings::valid_key("site key"));
        assert!(!TurnstileSettings::valid_key(&"x".repeat(513)));
    }
}
