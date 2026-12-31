mod admin;
mod forum;
mod user;

pub use admin::{
    AdminDashboardMetrics, AdminMemberRow, AdminSystemInfo, AuditLogEntry, CustomNavigationLink,
    FeedNavigationSettings, ForumExtendedSettings, ForumModeratorOption, ForumModeratorTarget,
    PendingPostItem, PrimaryNavigationSettings, ReportItem, SiteNavigationSettings, SocialLinks,
    TrashedPostItem, TrashedThreadItem, TurnstileSettings,
};
pub use forum::{
    classify_prefix_tone, encode_tag_component, BookmarkItem, Category, EditablePost, ForumGroup,
    ForumStats, NewReplyForm, NewThreadForm, NotificationItem, PostView, ReactForm, ReactionCount,
    SearchHit, SubforumLink, SubnavShortcut, ThreadDetail, ThreadPreview, ThreadSummary,
};
pub use user::{ProfilePostSummary, UserProfile};

use serde::Serialize;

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

    #[test]
    fn classifies_semantic_and_deterministic_prefix_tones() {
        assert_eq!(super::classify_prefix_tone("Guide"), "teal");
        assert_eq!(super::classify_prefix_tone("Rehber"), "teal");
        assert_eq!(super::classify_prefix_tone("Deals"), "amber");
        assert_eq!(super::classify_prefix_tone("Bug Report"), "rose");
        assert_eq!(super::classify_prefix_tone("Showcase"), "indigo");

        let custom = super::classify_prefix_tone("NeoTiler");
        assert!(matches!(custom, "slate" | "indigo" | "sky"));
        assert_eq!(custom, super::classify_prefix_tone("neotiler"));
    }
}
