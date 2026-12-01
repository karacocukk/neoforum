use crate::{
    i18n::UiText,
    models::{
        AdminMemberRow, AuditLogEntry, BookmarkItem, Category, EditablePost, ForumStats,
        Pagination, PostView, ProfilePostSummary, ReactionCount, ReportItem, SearchHit,
        ThreadDetail, ThreadPreview, ThreadSummary, UserProfile,
    },
};
use askama::Template;

#[derive(Template)]
#[template(path = "trending.html")]
pub(crate) struct TrendingTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) page_title: String,
    pub(crate) page_subtitle: String,
    pub(crate) active_category: Option<Category>,
    pub(crate) threads: Vec<ThreadSummary>,
    pub(crate) pagination: Pagination,
    pub(crate) categories: Vec<Category>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forums.html")]
pub(crate) struct ForumsTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) categories: Vec<Category>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "thread.html")]
pub(crate) struct ThreadTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) thread: ThreadDetail,
    pub(crate) posts: Vec<PostView>,
    pub(crate) pagination: Pagination,
    pub(crate) sort_by_reactions: bool,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) can_moderate: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "new_thread.html")]
pub(crate) struct NewThreadTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) categories: Vec<Category>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) selected_category_id: i64,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "admin_access.html")]
pub(crate) struct AdminAccessTemplate {
    pub(crate) ui: UiText,
    pub(crate) mode: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) active_tab: String,
    pub(crate) stats: ForumStats,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "install.html")]
pub(crate) struct InstallerTemplate {
    pub(crate) site_name: String,
    pub(crate) ui: UiText,
    pub(crate) language: String,
    pub(crate) csrf_token: String,
}

#[derive(Template)]
#[template(path = "admin.html")]
pub(crate) struct AdminTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) categories: Vec<Category>,
    pub(crate) members: Vec<AdminMemberRow>,
    pub(crate) open_reports: Vec<ReportItem>,
    pub(crate) audit_logs: Vec<AuditLogEntry>,
    pub(crate) language: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "partials/preview.html")]
pub(crate) struct PreviewPartial {
    pub(crate) ui: UiText,
    pub(crate) preview: ThreadPreview,
}

#[derive(Template)]
#[template(path = "partials/reactions.html")]
pub(crate) struct ReactionsPartial {
    pub(crate) post_id: i64,
    pub(crate) total_reactions: i64,
    pub(crate) reaction_summary: String,
    pub(crate) reactions: Vec<ReactionCount>,
}

#[derive(Template)]
#[template(path = "partials/post.html")]
pub(crate) struct PostPartial {
    pub(crate) ui: UiText,
    pub(crate) post: PostView,
    pub(crate) can_moderate: bool,
    pub(crate) csrf_token: String,
}

#[derive(Template)]
#[template(path = "partials/search_results.html")]
pub(crate) struct SearchPartial {
    pub(crate) ui: UiText,
    pub(crate) query: String,
    pub(crate) hits: Vec<SearchHit>,
}

#[derive(Template)]
#[template(path = "partials/bookmark_btn.html")]
pub(crate) struct BookmarkBtnPartial {
    pub(crate) ui: UiText,
    pub(crate) post_id: i64,
    pub(crate) is_bookmarked: bool,
}

#[derive(Template)]
#[template(path = "partials/report_btn.html")]
pub(crate) struct ReportBtnPartial {
    pub(crate) ui: UiText,
}

#[derive(Template)]
#[template(path = "profile.html")]
pub(crate) struct ProfileTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) profile: UserProfile,
    pub(crate) threads: Vec<ThreadSummary>,
    pub(crate) recent_posts: Vec<ProfilePostSummary>,
    pub(crate) is_own_profile: bool,
    pub(crate) can_ban_profile: bool,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "edit_post.html")]
pub(crate) struct EditPostTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) editable: EditablePost,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "bookmarks.html")]
pub(crate) struct BookmarksTemplate {
    pub(crate) ui: UiText,
    pub(crate) active_tab: String,
    pub(crate) bookmarks: Vec<BookmarkItem>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}
