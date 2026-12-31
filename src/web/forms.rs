use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct SearchQuery {
    pub(crate) q: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct PreviewBodyForm {
    pub(crate) body: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AttachmentUploadForm {
    pub(crate) data_url: String,
    pub(crate) csrf_token: String,
    pub(crate) thread_id: Option<i64>,
    pub(crate) category_id: Option<i64>,
}

#[derive(Deserialize)]
pub(crate) struct ReplyDraftForm {
    pub(crate) body: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct MoveThreadForm {
    pub(crate) category_id: i64,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct SetThreadPrefixForm {
    pub(crate) prefix: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct InstallQuery {
    pub(crate) lang: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct NewThreadQuery {
    pub(crate) cat: Option<i64>,
}

#[derive(Deserialize, Default)]
pub(crate) struct TagPageQuery {
    pub(crate) tag: Option<String>,
    pub(crate) page: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct PageQuery {
    pub(crate) page: Option<usize>,
}

#[derive(Deserialize, Default)]
pub(crate) struct CategoryFilterQuery {
    pub(crate) page: Option<usize>,
    pub(crate) sort: Option<String>,
    pub(crate) prefix: Option<String>,
    pub(crate) status: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ThreadSortQuery {
    pub(crate) view: Option<String>,
    pub(crate) page: Option<usize>,
}

#[derive(Deserialize)]
pub(crate) struct CsrfOnlyForm {
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct SignatureForm {
    pub(crate) signature: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct AccountQuery {
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AccountProfileForm {
    pub username: String,
    pub(crate) avatar_upload_data: Option<String>,
    pub(crate) remove_avatar: Option<String>,
    pub(crate) bio: String,
    pub(crate) location: String,
    pub(crate) website: String,
    pub(crate) signature: String,
    pub(crate) email_followed_replies: Option<String>,
    pub(crate) email_followed_replies_present: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct EmailUnsubscribeQuery {
    pub(crate) token: Option<String>,
    pub(crate) thread: Option<i64>,
}

#[derive(Deserialize)]
pub(crate) struct AccountEmailForm {
    pub(crate) email: String,
    pub(crate) current_password: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AccountPasswordForm {
    pub(crate) current_password: String,
    pub(crate) new_password: String,
    pub(crate) confirm_password: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AccountDeleteForm {
    pub current_password: String,
    pub csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct ResolveReportForm {
    pub(crate) resolution: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct EditPostForm {
    pub(crate) body: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct MemberActionForm {
    pub(crate) enable: String,
    pub(crate) redirect: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct MemberModerationNoteForm {
    pub reason: String,
    pub days: Option<i64>,
    pub csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminSetupForm {
    pub(crate) forum_name: String,
    pub(crate) forum_logo_url: String,
    pub(crate) logo_upload_data: Option<String>,
    pub(crate) language: String,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) password_confirm: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminLoginForm {
    pub(crate) login: String,
    pub(crate) password: String,
    pub(crate) remember_me: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct RegisterForm {
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) password_confirm: String,
    pub(crate) turnstile_token: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct LogoutForm {
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminSettingsForm {
    pub(crate) forum_name: String,
    pub(crate) forum_logo_url: String,
    pub(crate) logo_upload_data: Option<String>,
    pub(crate) tagline: Option<String>,
    pub(crate) homepage_title: Option<String>,
    pub(crate) homepage_content: Option<String>,
    pub(crate) language: String,
    pub(crate) registration_open: Option<String>,
    pub(crate) announcement_text: Option<String>,
    pub(crate) announcement_style: Option<String>,
    pub(crate) new_account_cooldown_mins: Option<i64>,
    pub(crate) group: Option<String>,
    pub(crate) analytics_ga_id: Option<String>,
    pub(crate) upload_max_kb: Option<i64>,
    pub(crate) upload_webp_enabled: Option<String>,
    pub(crate) upload_webp_enabled_present: Option<String>,
    pub(crate) upload_max_dimension: Option<i64>,
    pub(crate) social_website_url: Option<String>,
    pub(crate) social_x_url: Option<String>,
    pub(crate) social_facebook_url: Option<String>,
    pub(crate) social_linkedin_url: Option<String>,
    pub(crate) social_youtube_url: Option<String>,
    pub(crate) social_github_url: Option<String>,
    pub(crate) social_discord_url: Option<String>,
    pub(crate) nav_show_trending: Option<String>,
    pub(crate) nav_show_trending_present: Option<String>,
    pub(crate) nav_show_forums: Option<String>,
    pub(crate) nav_show_forums_present: Option<String>,
    pub(crate) nav_show_latest: Option<String>,
    pub(crate) nav_show_latest_present: Option<String>,
    pub(crate) nav_show_unanswered: Option<String>,
    pub(crate) nav_show_unanswered_present: Option<String>,
    pub(crate) nav_show_top: Option<String>,
    pub(crate) nav_show_top_present: Option<String>,
    pub(crate) nav_show_guides: Option<String>,
    pub(crate) nav_show_guides_present: Option<String>,
    pub(crate) site_nav_show_home: Option<String>,
    pub(crate) site_nav_show_home_present: Option<String>,
    pub(crate) site_nav_show_top: Option<String>,
    pub(crate) site_nav_show_top_present: Option<String>,
    pub(crate) site_nav_show_guides: Option<String>,
    pub(crate) site_nav_show_guides_present: Option<String>,
    pub(crate) custom_nav_links_present: Option<String>,
    pub(crate) custom_nav_label_0: Option<String>,
    pub(crate) custom_nav_url_0: Option<String>,
    pub(crate) custom_nav_new_tab_0: Option<String>,
    pub(crate) custom_nav_label_1: Option<String>,
    pub(crate) custom_nav_url_1: Option<String>,
    pub(crate) custom_nav_new_tab_1: Option<String>,
    pub(crate) custom_nav_label_2: Option<String>,
    pub(crate) custom_nav_url_2: Option<String>,
    pub(crate) custom_nav_new_tab_2: Option<String>,
    pub(crate) custom_nav_label_3: Option<String>,
    pub(crate) custom_nav_url_3: Option<String>,
    pub(crate) custom_nav_new_tab_3: Option<String>,
    pub(crate) custom_nav_label_4: Option<String>,
    pub(crate) custom_nav_url_4: Option<String>,
    pub(crate) custom_nav_new_tab_4: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminSecuritySettingsForm {
    pub(crate) turnstile_site_key: Option<String>,
    pub(crate) turnstile_secret_key: Option<String>,
    pub(crate) clear_turnstile_secret: Option<String>,
    pub(crate) spam_settings_present: Option<String>,
    pub(crate) stopforumspam_enabled: Option<String>,
    pub(crate) link_approval_enabled: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct NewCategoryForm {
    pub(crate) node_type: Option<String>,
    pub(crate) parent_id: Option<String>,
    pub(crate) name: String,
    pub(crate) custom_slug: Option<String>,
    pub(crate) description: String,
    pub(crate) sort_order: Option<String>,
    pub(crate) display_in_list: Option<String>,
    pub(crate) display_in_list_present: Option<String>,
    pub(crate) allow_posting: Option<String>,
    pub(crate) allow_posting_present: Option<String>,
    pub(crate) view_access: Option<String>,
    pub(crate) post_access: Option<String>,
    pub(crate) reply_access: Option<String>,
    pub(crate) link_url: Option<String>,
    pub(crate) subnav_enabled: Option<String>,
    pub(crate) subnav_enabled_present: Option<String>,
    pub(crate) subnav_label: Option<String>,
    pub(crate) subnav_order: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct EditCategoryForm {
    pub(crate) node_type: Option<String>,
    pub(crate) parent_id: Option<String>,
    pub(crate) name: String,
    pub(crate) custom_slug: Option<String>,
    pub(crate) description: String,
    pub(crate) sort_order: Option<String>,
    pub(crate) display_in_list: Option<String>,
    pub(crate) display_in_list_present: Option<String>,
    pub(crate) allow_posting: Option<String>,
    pub(crate) allow_posting_present: Option<String>,
    pub(crate) view_access: Option<String>,
    pub(crate) post_access: Option<String>,
    pub(crate) reply_access: Option<String>,
    pub(crate) link_url: Option<String>,
    pub(crate) subnav_enabled: Option<String>,
    pub(crate) subnav_enabled_present: Option<String>,
    pub(crate) subnav_label: Option<String>,
    pub(crate) subnav_order: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct ReorderCategoryForm {
    pub(crate) direction: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct DeleteCategoryForm {
    pub(crate) move_to_category_id: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct AdminNoticeQuery {
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct AdminMembersQuery {
    pub(crate) q: Option<String>,
    pub(crate) filter: Option<String>,
    pub(crate) page: Option<usize>,
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct AdminModerationQuery {
    pub(crate) report_status: Option<String>,
    pub(crate) log_filter: Option<String>,
    pub(crate) page: Option<usize>,
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct AdminEmailQuery {
    pub(crate) tab: Option<String>,
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
    pub(crate) detail: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct AdminMailSettingsForm {
    pub(crate) site_base_url: Option<String>,
    pub(crate) provider: String,
    pub(crate) from_name: Option<String>,
    pub(crate) from_email: Option<String>,
    pub(crate) reply_to: Option<String>,
    pub(crate) smtp_host: Option<String>,
    pub(crate) smtp_port: Option<String>,
    pub(crate) smtp_security: Option<String>,
    pub(crate) smtp_username: Option<String>,
    pub(crate) smtp_password: Option<String>,
    pub(crate) clear_smtp_password: Option<String>,
    pub(crate) api_key: Option<String>,
    pub(crate) clear_api_key: Option<String>,
    pub(crate) mailgun_domain: Option<String>,
    pub(crate) mailgun_region: Option<String>,
    pub(crate) postmark_stream: Option<String>,
    pub(crate) require_email_verification: Option<String>,
    pub(crate) require_email_verification_present: Option<String>,
    pub(crate) send_welcome_email: Option<String>,
    pub(crate) send_welcome_email_present: Option<String>,
    pub(crate) send_followed_reply_emails: Option<String>,
    pub(crate) send_followed_reply_emails_present: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminMailTestForm {
    pub(crate) recipient: String,
    pub(crate) template_key: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminMailTemplateForm {
    pub(crate) subject: String,
    pub(crate) html_body: String,
    pub(crate) text_body: Option<String>,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct AdminMailLogRetentionForm {
    pub(crate) retention_days: u16,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct ForgotPasswordForm {
    pub(crate) email: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct ResetPasswordForm {
    pub(crate) token: String,
    pub(crate) new_password: String,
    pub(crate) confirm_password: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize)]
pub(crate) struct VerifyEmailForm {
    pub(crate) token: String,
    pub(crate) csrf_token: String,
}

#[derive(Deserialize, Default)]
pub(crate) struct AuthPageQuery {
    pub(crate) notice: Option<String>,
    pub(crate) err: Option<String>,
}
