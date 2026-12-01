use chrono::{DateTime, Datelike, Utc};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Clone, Debug, Deserialize)]
pub struct UiText {
    pub locale: String,
    pub nav_latest: String,
    pub nav_forums: String,
    pub nav_new_posts: String,
    pub nav_unanswered: String,
    pub nav_wiki: String,
    pub nav_home: String,
    pub nav_forum_list: String,
    pub nav_post_thread: String,
    pub search: String,
    pub sign_in: String,
    pub register: String,
    pub sign_out: String,
    pub admin: String,
    pub threads: String,
    pub messages: String,
    pub members: String,
    pub post_thread: String,
    pub filters: String,
    pub filter_forum: String,
    pub all_forums: String,
    pub empty_discussions: String,
    pub empty_forums: String,
    pub no_posts: String,
    pub mark_read: String,
    pub replies: String,
    pub views: String,
    pub thread_starter: String,
    pub start_date: String,
    pub sort_reactions: String,
    pub sort_date: String,
    pub jump_new: String,
    pub reply: String,
    pub write_reply: String,
    pub reply_as: String,
    pub reply_hint: String,
    pub write_reply_placeholder: String,
    pub post_reply: String,
    pub create_account: String,
    pub copy_link: String,
    pub forum_name: String,
    pub logo_image: String,
    pub optional: String,
    pub save: String,
    pub forum_identity: String,
    pub identity_hint: String,
    pub forums: String,
    pub categories_hint: String,
    pub description: String,
    pub create_forum: String,
    pub no_forums_yet: String,
    pub settings: String,
    pub view_forum: String,
    pub administration: String,
    pub signed_in_as: String,
    pub language: String,
    pub language_english: String,
    pub language_turkish: String,
    pub browse_forums_hint: String,
    pub once_admin_adds: String,
    pub username: String,
    pub email: String,
    pub password: String,
    pub confirm_password: String,
    pub forum_owner: String,
    pub username_or_email: String,
    pub password_minimum: String,
    pub submit_setup: String,
    pub setup_intro: String,
    pub setup_title: String,
    pub setup_kicker: String,
    pub local_data: String,
    pub open_source: String,
    pub self_hosted: String,
    pub first_run: String,
    pub original_poster: String,
    pub joined: String,
    pub new_badge: String,
    pub share_post: String,
    pub bookmark: String,
    pub report: String,
    pub reaction: String,
    pub like: String,
    pub love: String,
    pub helpful: String,
    pub quote: String,
    pub started_by: String,
    pub no_search_results: String,
    pub footer_forums: String,
    pub footer_powered_prefix: String,
    pub footer_powered_suffix: String,
    pub reply_count: String,
    pub view_count: String,
    pub latest_page_title: String,
    pub latest_page_subtitle: String,
    pub new_posts_page_title: String,
    pub new_posts_page_subtitle: String,
    pub unanswered_page_title: String,
    pub unanswered_page_subtitle: String,
    pub wikipost_page_subtitle: String,
    pub thread_label: String,
    pub thread_label_placeholder: String,
    pub thread_title_label: String,
    pub thread_title_placeholder: String,
    pub thread_body_label: String,
    pub thread_body_placeholder: String,
    pub first_post_wiki: String,
    pub cancel: String,
    pub thread_sorted_by_reaction: String,
    pub join_community: String,
    pub register_intro: String,
    pub login_intro: String,
    pub already_registered: String,
    pub new_to_forum: String,
    pub back_to_forum: String,
    pub logo_path_help: String,
    pub masthead_tip_lead: String,
    pub masthead_tip_link: String,
    pub reply_prompt_prefix: String,
    pub reply_login_link: String,
    pub reply_prompt_connector: String,
    pub reply_register_link: String,
    pub reply_prompt_suffix: String,
    pub preview: String,
    pub installer_document_title: String,
    pub installer_story_line1: String,
    pub installer_story_line2: String,
    pub installer_story_text: String,
    pub installer_side_note: String,
    pub logo_placeholder: String,
    pub logo_help: String,
    pub username_placeholder: String,
    pub email_placeholder: String,
    pub password_placeholder: String,
    pub password_confirm_placeholder: String,
    pub relative_fallback: String,
    pub just_now: String,
    pub ago_minutes: String,
    pub ago_hour_one: String,
    pub ago_hours: String,
    pub yesterday: String,
    pub ago_days: String,
    pub reaction_one: String,
    pub reactions_many: String,
    pub exact_date_pattern: String,
    pub month_abbreviations: Vec<String>,
    pub error_category_not_found: String,
    pub error_discussion_not_found: String,
    pub error_title_body_short: String,
    pub error_sign_in_reply: String,
    pub error_reply_empty: String,
    pub error_sign_in_react: String,
    pub error_language_unsupported: String,
    pub error_username_invalid: String,
    pub error_email_invalid: String,
    pub error_password_invalid: String,
    pub error_forum_identity_invalid: String,
    pub error_admin_create: String,
    pub error_admin_session_expired: String,
    pub error_category_invalid: String,
    pub error_category_exists: String,
    pub error_category_create: String,
    pub error_credentials: String,
    pub error_sign_in: String,
    pub error_user_exists: String,
    pub error_register: String,
    pub error_forum_settings_invalid: String,
    pub error_settings_save: String,
    pub error_internal: String,
    pub error_csrf_invalid: String,
    pub error_rate_limited: String,
    pub error_content_too_long: String,
    pub error_thread_locked: String,
    pub locked_badge: String,
    pub thread_locked_notice: String,
    pub mod_pin: String,
    pub mod_unpin: String,
    pub mod_lock: String,
    pub mod_unlock: String,
    pub mod_delete_thread: String,
    pub mod_delete_post: String,
    pub mod_confirm_delete_thread: String,
    pub mod_confirm_delete_post: String,
    pub pagination_prev: String,
    pub pagination_next: String,
    pub pagination_label: String,
    pub audit_log_title: String,
    pub audit_log_hint: String,
    pub audit_log_empty: String,
    pub error_user_not_found: String,
    pub bookmarks_title: String,
    pub bookmarks_subtitle: String,
    pub bookmarks_empty: String,
    pub profile_signature_label: String,
    pub profile_signature_placeholder: String,
    pub profile_recent_threads: String,
    pub profile_recent_posts: String,
    pub report_queue_title: String,
    pub report_queue_hint: String,
    pub report_queue_empty: String,
    pub reported_by: String,
    pub report_resolve: String,
    pub report_dismiss: String,
    pub edit_post_title: String,
    pub edit_post_btn: String,
    pub edited_label: String,
    pub banned_badge: String,
    pub mod_make_moderator: String,
    pub mod_revoke_moderator: String,
    pub mod_ban_user: String,
    pub mod_unban_user: String,
    pub admin_members_title: String,
    pub admin_members_hint: String,
    pub reaction_like: String,
    pub reaction_love: String,
    pub reaction_helpful: String,
    pub aria_breadcrumb: String,
    pub aria_primary_navigation: String,
    pub aria_forum_navigation: String,
    pub aria_page_jump: String,
    pub wide_layout_toggle: String,
    pub theme_toggle: String,
    pub unanswered_title: String,
    pub scroll_to_top: String,
    pub scroll_to_bottom: String,
    pub sticky_thread: String,
    pub reported_status: String,
    pub logo_url_placeholder: String,
}

impl UiText {
    pub fn new(language: &str) -> Self {
        static EN: OnceLock<UiText> = OnceLock::new();
        static TR: OnceLock<UiText> = OnceLock::new();
        if language == "tr" {
            TR.get_or_init(|| {
                serde_json::from_str(include_str!("../locales/tr.json"))
                    .expect("valid Turkish locale file")
            })
            .clone()
        } else {
            EN.get_or_init(|| {
                serde_json::from_str(include_str!("../locales/en.json"))
                    .expect("valid English locale file")
            })
            .clone()
        }
    }
}

pub fn format_relative_time(rfc3339: &str, language: &str) -> String {
    let ui = UiText::new(language);
    let Ok(dt) = DateTime::parse_from_rfc3339(rfc3339) else {
        return ui.relative_fallback;
    };
    let mins = (Utc::now() - dt.with_timezone(&Utc)).num_minutes();
    if mins < 1 {
        return ui.just_now;
    }
    if mins < 60 {
        return ui.ago_minutes.replace("{count}", &mins.to_string());
    }
    if mins < 1440 {
        let hours = mins / 60;
        return if hours == 1 {
            ui.ago_hour_one
        } else {
            ui.ago_hours.replace("{count}", &hours.to_string())
        };
    }
    let days = mins / 1440;
    if days == 1 {
        ui.yesterday
    } else {
        ui.ago_days.replace("{count}", &days.to_string())
    }
}

pub fn format_joined_date(rfc3339: &str, language: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| {
            let ui = UiText::new(language);
            format!(
                "{} {}",
                ui.month_abbreviations[dt.month0() as usize],
                dt.year()
            )
        })
        .unwrap_or_else(|_| "2026".to_string())
}

pub fn format_exact_date(rfc3339: &str, language: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| {
            let ui = UiText::new(language);
            ui.exact_date_pattern
                .replace("{month}", &ui.month_abbreviations[dt.month0() as usize])
                .replace("{day}", &dt.day().to_string())
                .replace("{year}", &dt.year().to_string())
                .replace("{time}", &dt.format("%H:%M").to_string())
        })
        .unwrap_or_else(|_| rfc3339.to_string())
}

pub fn format_reaction_count(total: i64, language: &str) -> String {
    if total <= 0 {
        return String::new();
    }
    let ui = UiText::new(language);
    if total == 1 {
        ui.reaction_one
    } else {
        ui.reactions_many.replace("{count}", &total.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::UiText;

    #[test]
    fn loads_english_and_turkish_locales() {
        let en = UiText::new("en");
        let tr = UiText::new("tr");
        assert_eq!(en.locale, "en");
        assert_eq!(tr.locale, "tr");
        assert!(!en.error_rate_limited.is_empty());
        assert!(!tr.error_rate_limited.is_empty());
    }
}
