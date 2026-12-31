use crate::{
    i18n::UiText,
    mail::{EmailTemplateRow, MailLogEntry, MailSettings},
    models::{
        AdminDashboardMetrics, AdminMemberRow, AdminSystemInfo, BookmarkItem, Category,
        CustomNavigationLink, EditablePost, ForumExtendedSettings, ForumGroup,
        ForumModeratorOption, ForumModeratorTarget, ForumStats, Pagination, PendingPostItem,
        PostView, ProfilePostSummary, ReactionCount, ReportItem, SearchHit, ThreadDetail,
        ThreadPreview, ThreadSummary, TrashedPostItem, TrashedThreadItem, UserProfile,
    },
};
use askama::Template;

pub(crate) struct ForumFilterLink {
    pub(crate) label: String,
    pub(crate) url: String,
    pub(crate) active: bool,
    pub(crate) count: Option<usize>,
    pub(crate) tone: Option<String>,
}

pub(crate) struct ActiveFilterChip {
    pub(crate) label: String,
    pub(crate) remove_url: String,
}

#[derive(Default)]
pub(crate) struct ForumFilterPanel {
    pub(crate) enabled: bool,
    pub(crate) has_active: bool,
    pub(crate) active_count: usize,
    pub(crate) reset_url: String,
    pub(crate) sort_options: Vec<ForumFilterLink>,
    pub(crate) prefix_options: Vec<ForumFilterLink>,
    pub(crate) status_options: Vec<ForumFilterLink>,
    pub(crate) active_chips: Vec<ActiveFilterChip>,
}

pub(crate) struct ForumThreadSection {
    pub(crate) forum: Category,
    pub(crate) threads: Vec<ThreadSummary>,
}

pub(crate) struct TagIndexSection {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) count: usize,
    pub(crate) tone: String,
    pub(crate) color: String,
    pub(crate) description: String,
    pub(crate) threads: Vec<ThreadSummary>,
    pub(crate) has_more: bool,
}

#[derive(Template)]
#[template(path = "forum/trending.html")]
pub(crate) struct TrendingTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) page_title: String,
    pub(crate) document_title: String,
    pub(crate) canonical_url: String,
    pub(crate) robots_noindex: bool,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) is_homepage: bool,
    pub(crate) website_schema_json: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
    pub(crate) active_category: Option<Category>,
    pub(crate) category_path: Vec<Category>,
    pub(crate) tag_filter: Option<String>,
    pub(crate) tag_description: String,
    pub(crate) can_post_in_category: bool,
    pub(crate) child_nodes: Vec<Category>,
    pub(crate) forum_filter: ForumFilterPanel,
    pub(crate) threads: Vec<ThreadSummary>,
    pub(crate) pagination: Pagination,
    pub(crate) categories: Vec<Category>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

impl TrendingTemplate {
    pub(crate) fn show_thread_board(&self) -> bool {
        self.active_category
            .as_ref()
            .is_none_or(|c| !c.is_category())
    }
}

#[derive(Template)]
#[template(path = "forum/tags.html")]
pub(crate) struct TagsIndexTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) document_title: String,
    pub(crate) canonical_url: String,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
    pub(crate) tags: Vec<TagIndexSection>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forum/forums.html")]
pub(crate) struct ForumsTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) document_title: String,
    pub(crate) canonical_url: String,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) is_homepage: bool,
    pub(crate) website_schema_json: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
    pub(crate) groups: Vec<ForumGroup>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forum/category.html")]
pub(crate) struct CategoryPageTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) document_title: String,
    pub(crate) canonical_url: String,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
    pub(crate) category: Category,
    pub(crate) category_path: Vec<Category>,
    pub(crate) forum_sections: Vec<ForumThreadSection>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forum/thread.html")]
pub(crate) struct ThreadTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) canonical_url: String,
    pub(crate) robots_content: String,
    pub(crate) schema_json: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) active_tab: String,
    pub(crate) thread: ThreadDetail,
    pub(crate) category_path: Vec<Category>,
    pub(crate) posts: Vec<PostView>,
    pub(crate) pagination: Pagination,
    pub(crate) sort_by_reactions: bool,
    pub(crate) move_forums: Vec<MoveForumOption>,
    pub(crate) prefix_options: Vec<PrefixOption>,
    pub(crate) share_links: Vec<ThreadShareLink>,
    pub(crate) is_following: bool,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) can_moderate: bool,
    pub(crate) can_reply: bool,
    pub(crate) thread_locked: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) attachment_max_kb: i64,
    pub(crate) composer_preview_url: String,
    pub(crate) composer_draft_url: String,
    pub(crate) composer_thread_id: String,
    pub(crate) composer_value: String,
    pub(crate) composer_placeholder: String,
    pub(crate) render_us: u128,
}

pub(crate) struct ThreadShareLink {
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) href: String,
}

pub(crate) struct MoveForumOption {
    pub(crate) id: i64,
    pub(crate) label: String,
}

pub(crate) struct PrefixOption {
    pub(crate) name: String,
    pub(crate) selected: bool,
}

pub(crate) struct ForumPickerNode {
    pub(crate) id: i64,
    pub(crate) parent_id: i64,
    pub(crate) name: String,
    pub(crate) depth: usize,
    pub(crate) is_category: bool,
    pub(crate) is_selectable: bool,
    pub(crate) has_children: bool,
}

#[derive(Template)]
#[template(path = "forum/new_thread.html")]
pub(crate) struct NewThreadTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) categories: Vec<Category>,
    pub(crate) forum_picker_nodes: Vec<ForumPickerNode>,
    pub(crate) prefix_suggestions: Vec<String>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) selected_category_id: i64,
    pub(crate) attachment_max_kb: i64,
    pub(crate) composer_preview_url: String,
    pub(crate) composer_draft_url: String,
    pub(crate) composer_thread_id: String,
    pub(crate) composer_value: String,
    pub(crate) composer_placeholder: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "auth/access.html")]
pub(crate) struct AdminAccessTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) mode: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) active_tab: String,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) turnstile_enabled: bool,
    pub(crate) turnstile_site_key: String,
    pub(crate) stats: ForumStats,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "auth/forgot_password.html")]
pub(crate) struct ForgotPasswordTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) active_tab: String,
    pub(crate) mail_enabled: bool,
    pub(crate) sent: bool,
    pub(crate) error_text: String,
    pub(crate) stats: ForumStats,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "auth/reset_password.html")]
pub(crate) struct ResetPasswordTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) active_tab: String,
    pub(crate) token: String,
    pub(crate) token_valid: bool,
    pub(crate) target_username: String,
    pub(crate) error_text: String,
    pub(crate) stats: ForumStats,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "auth/verify_email.html")]
pub(crate) struct VerifyEmailTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) active_tab: String,
    pub(crate) awaiting_confirmation: bool,
    pub(crate) verified: bool,
    pub(crate) verified_username: String,
    pub(crate) stats: ForumStats,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "auth/unsubscribe.html")]
pub(crate) struct EmailUnsubscribeTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
    pub(crate) valid: bool,
    pub(crate) completed: bool,
    pub(crate) token: String,
    pub(crate) thread_id: i64,
    pub(crate) thread_title: String,
    pub(crate) status_message: String,
}

#[derive(Template)]
#[template(path = "auth/install.html")]
pub(crate) struct InstallerTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) language: String,
    pub(crate) csrf_token: String,
}

pub(crate) struct AdminAuditRow {
    pub(crate) actor_name: String,
    pub(crate) action_label: String,
    pub(crate) action_tone: String,
    pub(crate) details: String,
    pub(crate) created_ago: String,
}

#[derive(Template)]
#[template(path = "admin/dashboard.html")]
pub(crate) struct AdminDashboardTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) metrics: AdminDashboardMetrics,
    pub(crate) open_reports: Vec<ReportItem>,
    pub(crate) recent_threads: Vec<ThreadSummary>,
    pub(crate) audit_logs: Vec<AdminAuditRow>,
    pub(crate) cookie_secure: bool,
    pub(crate) has_custom_logo: bool,
}

pub(crate) struct AdminTagRow {
    pub(crate) name: String,
    pub(crate) count: usize,
    pub(crate) color: String,
    pub(crate) text_color: String,
    pub(crate) description: String,
}

#[derive(Template)]
#[template(path = "admin/tags.html")]
pub(crate) struct AdminTagsTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) tags: Vec<AdminTagRow>,
}

#[derive(Template)]
#[template(path = "admin/settings.html")]
pub(crate) struct AdminSettingsTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) settings: ForumExtendedSettings,
    pub(crate) settings_group: String,
    pub(crate) custom_nav_slots: Vec<CustomNavigationLink>,
}

#[derive(Template)]
#[template(path = "admin/security.html")]
pub(crate) struct AdminSecurityTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) settings_section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) turnstile_site_key: String,
    pub(crate) turnstile_secret_saved: bool,
    pub(crate) turnstile_secret_configured: bool,
    pub(crate) turnstile_active: bool,
    pub(crate) cookie_secure: bool,
    pub(crate) trust_proxy: bool,
    pub(crate) require_email_verification: bool,
    pub(crate) stopforumspam_enabled: bool,
    pub(crate) link_approval_enabled: bool,
}

#[derive(Template)]
#[template(path = "admin/email.html")]
pub(crate) struct AdminEmailTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) settings_section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) admin_email: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) mail: MailSettings,
    pub(crate) detected_base_url: String,
    pub(crate) templates: Vec<EmailTemplateRow>,
    pub(crate) active_template_key: String,
    pub(crate) mail_logs: Vec<MailLogEntry>,
}

#[derive(Template)]
#[template(path = "admin/forums.html")]
pub(crate) struct AdminForumsTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) categories: Vec<Category>,
}

#[derive(Template)]
#[template(path = "admin/members.html")]
pub(crate) struct AdminMembersTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) members: Vec<AdminMemberRow>,
    pub(crate) query: String,
    pub(crate) filter: String,
    pub(crate) pagination: Pagination,
}

#[derive(Template)]
#[template(path = "admin/member_forum_moderation.html")]
pub(crate) struct AdminMemberForumModerationTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) target: ForumModeratorTarget,
    pub(crate) categories: Vec<ForumModeratorOption>,
}

#[derive(Template)]
#[template(path = "admin/moderation.html")]
pub(crate) struct AdminModerationTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) settings_section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) reports: Vec<ReportItem>,
    pub(crate) report_status: String,
    pub(crate) pending_posts: Vec<PendingPostItem>,
    pub(crate) trashed_threads: Vec<TrashedThreadItem>,
    pub(crate) trashed_posts: Vec<TrashedPostItem>,
    pub(crate) is_admin: bool,
    pub(crate) audit_logs: Vec<AdminAuditRow>,
    pub(crate) log_filter: String,
    pub(crate) pagination: Pagination,
}

#[derive(Template)]
#[template(path = "admin/system.html")]
pub(crate) struct AdminSystemTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) section: String,
    pub(crate) settings_section: String,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) admin_name: String,
    pub(crate) csrf_token: String,
    pub(crate) open_reports_count: i64,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) sys: AdminSystemInfo,
    pub(crate) metrics: AdminDashboardMetrics,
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
    pub(crate) base_path: String,
    pub(crate) post_id: i64,
    pub(crate) total_reactions: i64,
    pub(crate) reaction_summary: String,
    pub(crate) reactions: Vec<ReactionCount>,
}

#[derive(Template)]
#[template(path = "partials/post.html")]
pub(crate) struct PostPartial {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) post: PostView,
    pub(crate) can_moderate: bool,
    pub(crate) can_reply: bool,
    pub(crate) thread_locked: bool,
    pub(crate) account_name: String,
    pub(crate) csrf_token: String,
}

#[derive(Template)]
#[template(path = "partials/search_results.html")]
pub(crate) struct SearchPartial {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) query: String,
    pub(crate) hits: Vec<SearchHit>,
}

#[derive(Template)]
#[template(path = "partials/bookmark_btn.html")]
pub(crate) struct BookmarkBtnPartial {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) post_id: i64,
    pub(crate) is_bookmarked: bool,
}

#[derive(Template)]
#[template(path = "partials/report_btn.html")]
pub(crate) struct ReportBtnPartial {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) post_id: i64,
    pub(crate) is_reported: bool,
}

#[derive(Template)]
#[template(path = "forum/profile.html")]
pub(crate) struct ProfileTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) canonical_url: String,
    pub(crate) robots_content: String,
    pub(crate) meta_description: String,
    pub(crate) og_image_url: String,
    pub(crate) profile_schema_json: String,
    pub(crate) breadcrumb_schema_json: String,
    pub(crate) csp_nonce: String,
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
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forum/not_found.html")]
pub(crate) struct NotFoundTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) heading: String,
    pub(crate) message: String,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "forum/edit_post.html")]
pub(crate) struct EditPostTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) editable: EditablePost,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) attachment_max_kb: i64,
    pub(crate) composer_preview_url: String,
    pub(crate) composer_draft_url: String,
    pub(crate) composer_thread_id: String,
    pub(crate) composer_value: String,
    pub(crate) composer_placeholder: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "account/bookmarks.html")]
pub(crate) struct BookmarksTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) bookmarks: Vec<BookmarkItem>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "account/profile.html")]
pub(crate) struct AccountProfileTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) profile: UserProfile,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "account/notifications.html")]
pub(crate) struct NotificationsTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) notifications: Vec<crate::models::NotificationItem>,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}

#[derive(Template)]
#[template(path = "account/security.html")]
pub(crate) struct AccountSecurityTemplate {
    pub(crate) ui: UiText,
    pub(crate) base_path: String,
    pub(crate) active_tab: String,
    pub(crate) profile: UserProfile,
    pub(crate) mail_enabled: bool,
    pub(crate) notice_text: String,
    pub(crate) error_text: String,
    pub(crate) stats: ForumStats,
    pub(crate) site_name: String,
    pub(crate) logo_url: String,
    pub(crate) is_admin: bool,
    pub(crate) account_name: String,
    pub(crate) account_avatar_url: String,
    pub(crate) csrf_token: String,
    pub(crate) render_us: u128,
}
