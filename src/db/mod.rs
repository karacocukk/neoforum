mod mail;
mod migrations;
mod moderation;
mod nodes;
mod notifications;
mod tags;
mod threads;
mod users;

#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Result};
use std::sync::{Arc, Mutex};

use crate::models::{
    CustomNavigationLink, FeedNavigationSettings, ForumExtendedSettings, PrimaryNavigationSettings,
    ProfilePostSummary, SiteNavigationSettings, SocialLinks, ThreadSummary, TurnstileSettings,
    UserProfile,
};
use crate::permissions::Actor;

pub type UserProfileBundle = (UserProfile, Vec<ThreadSummary>, Vec<ProfilePostSummary>);
pub use moderation::PostSolutionTarget;
pub use tags::TagMetadata;
pub use threads::{RssThreadEntry, ViewTracker};
pub use users::AccountDeletionResult;

#[derive(Debug, Clone)]
pub struct ProfileUpdate<'a> {
    pub new_avatar_url: Option<&'a str>,
    pub clear_avatar: bool,
    pub bio: &'a str,
    pub location: &'a str,
    pub website: &'a str,
    pub signature: &'a str,
}

#[derive(Debug, Clone)]
pub struct NodeInput<'a> {
    pub node_type: &'a str,
    pub parent_id: Option<i64>,
    pub name: &'a str,
    pub custom_slug: Option<&'a str>,
    pub description: &'a str,
    pub sort_order: Option<i64>,
    pub display_in_list: bool,
    pub allow_posting: bool,
    pub view_access: &'a str,
    pub post_access: &'a str,
    pub reply_access: &'a str,
    pub link_url: &'a str,
    pub subnav_enabled: bool,
    pub subnav_label: &'a str,
    pub subnav_order: i64,
}

#[derive(Debug, Clone)]
pub struct MailSettingsUpdate<'a> {
    pub site_base_url: &'a str,
    pub provider: &'a str,
    pub from_name: &'a str,
    pub from_email: &'a str,
    pub reply_to: &'a str,
    pub smtp_host: &'a str,
    pub smtp_port: u16,
    pub smtp_security: &'a str,
    pub smtp_username: &'a str,
    pub smtp_password: &'a str,
    pub clear_smtp_password: bool,
    pub api_key: &'a str,
    pub clear_api_key: bool,
    pub mailgun_domain: &'a str,
    pub mailgun_region: &'a str,
    pub postmark_stream: &'a str,
    pub require_email_verification: bool,
    pub send_welcome_email: bool,
    pub send_followed_reply_emails: bool,
}

#[derive(Debug, Clone)]
pub struct FollowedReplyEmailTarget {
    pub user_id: i64,
    pub username: String,
    pub email: String,
    pub unsub_token: String,
    pub thread_title: String,
    pub thread_slug: String,
}

#[derive(Debug, Clone)]
pub struct DoctorSummary {
    pub integrity: String,
    pub journal_mode: String,
    pub schema_version: i64,
    pub admin_count: i64,
    pub category_count: i64,
    pub thread_count: i64,
    pub post_count: i64,
    pub user_count: i64,
    pub open_reports: i64,
}

#[derive(Debug, Clone)]
pub struct SessionContext {
    pub user_id: i64,
    pub username: String,
    pub avatar_url: String,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_forum_moderator: bool,
    pub is_banned: bool,
    pub csrf_token: String,
}

impl SessionContext {
    pub fn actor(&self) -> Actor {
        Actor {
            user_id: Some(self.user_id),
            is_admin: self.is_admin,
            is_moderator: self.is_moderator,
            is_forum_moderator: self.is_forum_moderator,
            is_banned: self.is_banned,
        }
    }
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &str) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;
            ",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn backup_to(&self, dest: &std::path::Path) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let dest_str = dest
            .to_str()
            .ok_or_else(|| rusqlite::Error::InvalidParameterName("non-UTF8 backup path".into()))?;
        conn.execute("VACUUM INTO ?1", params![dest_str])?;
        Ok(())
    }

    pub fn doctor_summary(&self) -> Result<DoctorSummary> {
        let conn = self.conn.lock().unwrap();
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let journal_mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        let schema_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let admin_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM users WHERE is_admin = 1", [], |r| {
                r.get(0)
            })?;
        let category_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
        let thread_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM threads WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let post_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM posts p JOIN threads t ON t.id = p.thread_id
             WHERE p.deleted_at IS NULL AND t.deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let user_count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let open_reports: i64 = conn.query_row(
            "SELECT COUNT(*) FROM post_reports WHERE status = 'open'",
            [],
            |r| r.get(0),
        )?;
        Ok(DoctorSummary {
            integrity,
            journal_mode,
            schema_version,
            admin_count,
            category_count,
            thread_count,
            post_count,
            user_count,
            open_reports,
        })
    }

    pub fn forum_settings(&self) -> Result<(String, String)> {
        let conn = self.conn.lock().unwrap();
        let name = conn.query_row(
            "SELECT value FROM forum_settings WHERE key = 'forum_name'",
            [],
            |r| r.get(0),
        )?;
        let logo = conn.query_row(
            "SELECT value FROM forum_settings WHERE key = 'forum_logo_url'",
            [],
            |r| r.get(0),
        )?;
        Ok((name, logo))
    }

    pub fn save_forum_settings(&self, name: &str, logo_url: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE forum_settings SET value = ?1 WHERE key = 'forum_name'",
            params![name.trim()],
        )?;
        conn.execute(
            "UPDATE forum_settings SET value = ?1 WHERE key = 'forum_logo_url'",
            params![logo_url.trim()],
        )?;
        Ok(())
    }

    pub fn forum_language(&self) -> String {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'forum_language'",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "en".into())
    }

    pub fn save_forum_language(&self, language: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("INSERT INTO forum_settings (key, value) VALUES ('forum_language', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![language])?;
        Ok(())
    }

    pub fn forum_extended_settings(&self) -> ForumExtendedSettings {
        let settings_map: std::collections::HashMap<String, String> = {
            let conn = self.conn.lock().unwrap();
            let mut map = std::collections::HashMap::new();
            if let Ok(mut stmt) = conn.prepare("SELECT key, value FROM forum_settings") {
                if let Ok(rows) =
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                {
                    for row in rows.flatten() {
                        map.insert(row.0, row.1);
                    }
                }
            }
            map
        };
        let get_str = |key: &str, default: &str| -> String {
            settings_map
                .get(key)
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };
        let forum_name = get_str("forum_name", "NeoForum");
        let logo_url = get_str("forum_logo_url", "");
        let tagline = get_str("forum_tagline", "");
        let homepage_title = get_str("homepage_title", "Yeni nesil forum");
        let homepage_content = if get_str("homepage_content", "latest") == "forums" {
            "forums".into()
        } else {
            "latest".into()
        };
        let language = get_str("forum_language", "en");
        let registration_open = get_str("registration_open", "1") != "0";
        let announcement_text = get_str("announcement_text", "");
        let announcement_style = match get_str("announcement_style", "info").as_str() {
            "warning" => "warning".into(),
            _ => "info".into(),
        };
        let new_account_cooldown_mins = get_str("new_account_cooldown_mins", "0")
            .parse::<i64>()
            .unwrap_or(0)
            .clamp(0, 1440);
        let analytics_ga_id =
            crate::security::normalize_ga_measurement_id(&get_str("analytics_ga_id", ""));
        let social_links = SocialLinks {
            website: SocialLinks::validated_url(&get_str("social_website_url", ""))
                .unwrap_or_default(),
            x: SocialLinks::validated_url(&get_str("social_x_url", "")).unwrap_or_default(),
            facebook: SocialLinks::validated_url(&get_str("social_facebook_url", ""))
                .unwrap_or_default(),
            linkedin: SocialLinks::validated_url(&get_str("social_linkedin_url", ""))
                .unwrap_or_default(),
            youtube: SocialLinks::validated_url(&get_str("social_youtube_url", ""))
                .unwrap_or_default(),
            github: SocialLinks::validated_url(&get_str("social_github_url", ""))
                .unwrap_or_default(),
            discord: SocialLinks::validated_url(&get_str("social_discord_url", ""))
                .unwrap_or_default(),
        };
        let turnstile = TurnstileSettings {
            site_key: get_str("turnstile_site_key", ""),
            secret_key: get_str("turnstile_secret_key", ""),
        };
        let stopforumspam_enabled = get_str("spam_stopforumspam_enabled", "0") == "1";
        let link_approval_enabled = get_str("spam_link_approval_enabled", "1") != "0";
        let upload_max_kb = get_str("upload_max_kb", "2048")
            .parse::<i64>()
            .unwrap_or(2048)
            .clamp(64, 20480);
        let upload_webp_enabled = get_str("upload_webp_enabled", "0") == "1";
        let upload_max_dimension = get_str("upload_max_dimension", "1920")
            .parse::<i64>()
            .unwrap_or(1920)
            .clamp(0, 8192);
        let legacy_navigation =
            serde_json::from_str::<PrimaryNavigationSettings>(&get_str("primary_navigation", ""))
                .unwrap_or_default();
        let site_navigation_json = get_str("site_navigation", "");
        let legacy_custom_links_configured =
            !site_navigation_json.trim().is_empty() || !legacy_navigation.custom_links.is_empty();
        let site_navigation_custom_links_configured =
            match get_str("site_navigation_custom_links_configured", "").as_str() {
                "1" => true,
                "0" => false,
                _ => legacy_custom_links_configured,
            };
        let navigation =
            serde_json::from_str::<FeedNavigationSettings>(&get_str("feed_navigation", ""))
                .unwrap_or(FeedNavigationSettings {
                    trending: legacy_navigation.trending,
                    forums: legacy_navigation.forums,
                    latest: legacy_navigation.latest,
                    unanswered: legacy_navigation.unanswered,
                    top: legacy_navigation.top,
                    guides: legacy_navigation.guides,
                });
        let mut site_navigation = serde_json::from_str::<SiteNavigationSettings>(
            &site_navigation_json,
        )
        .unwrap_or_else(|_| {
            let mut defaults = SiteNavigationSettings::default();
            defaults.custom_links.extend(legacy_navigation.custom_links);
            defaults
        });
        site_navigation.custom_links = site_navigation
            .custom_links
            .iter()
            .filter_map(|link| {
                CustomNavigationLink::validated(&link.label, &link.url, link.new_tab)
            })
            .take(5)
            .collect();
        ForumExtendedSettings {
            forum_name,
            logo_url,
            tagline,
            homepage_title,
            homepage_content,
            language,
            registration_open,
            announcement_text,
            announcement_style,
            new_account_cooldown_mins,
            analytics_ga_id,
            navigation,
            site_navigation,
            site_navigation_custom_links_configured,
            social_links,
            turnstile,
            stopforumspam_enabled,
            link_approval_enabled,
            upload_max_kb,
            upload_webp_enabled,
            upload_max_dimension,
        }
    }

    pub fn save_extended_settings(
        &self,
        actor_id: i64,
        settings: &ForumExtendedSettings,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let upsert = |key: &str, value: &str| -> Result<()> {
            conn.execute(
                "INSERT INTO forum_settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        };
        upsert("forum_name", settings.forum_name.trim())?;
        upsert("forum_logo_url", settings.logo_url.trim())?;
        upsert("forum_tagline", settings.tagline.trim())?;
        upsert("homepage_title", settings.homepage_title.trim())?;
        upsert(
            "homepage_content",
            if settings.homepage_content == "forums" {
                "forums"
            } else {
                "latest"
            },
        )?;
        upsert("forum_language", settings.language.trim())?;
        upsert(
            "registration_open",
            if settings.registration_open { "1" } else { "0" },
        )?;
        upsert("announcement_text", settings.announcement_text.trim())?;
        let style = if settings.announcement_style == "warning" {
            "warning"
        } else {
            "info"
        };
        upsert("announcement_style", style)?;
        let cooldown = settings
            .new_account_cooldown_mins
            .clamp(0, 1440)
            .to_string();
        upsert("new_account_cooldown_mins", &cooldown)?;
        let ga_id = crate::security::normalize_ga_measurement_id(&settings.analytics_ga_id);
        upsert("analytics_ga_id", &ga_id)?;
        upsert("social_website_url", &settings.social_links.website)?;
        upsert("social_x_url", &settings.social_links.x)?;
        upsert("social_facebook_url", &settings.social_links.facebook)?;
        upsert("social_linkedin_url", &settings.social_links.linkedin)?;
        upsert("social_youtube_url", &settings.social_links.youtube)?;
        upsert("social_github_url", &settings.social_links.github)?;
        upsert("social_discord_url", &settings.social_links.discord)?;
        upsert("turnstile_site_key", &settings.turnstile.site_key)?;
        upsert("turnstile_secret_key", &settings.turnstile.secret_key)?;
        upsert(
            "spam_stopforumspam_enabled",
            if settings.stopforumspam_enabled {
                "1"
            } else {
                "0"
            },
        )?;
        upsert(
            "spam_link_approval_enabled",
            if settings.link_approval_enabled {
                "1"
            } else {
                "0"
            },
        )?;
        upsert(
            "upload_max_kb",
            &settings.upload_max_kb.clamp(64, 20480).to_string(),
        )?;
        upsert(
            "upload_webp_enabled",
            if settings.upload_webp_enabled {
                "1"
            } else {
                "0"
            },
        )?;
        upsert(
            "upload_max_dimension",
            &settings.upload_max_dimension.clamp(0, 8192).to_string(),
        )?;
        upsert(
            "site_navigation_custom_links_configured",
            if settings.site_navigation_custom_links_configured {
                "1"
            } else {
                "0"
            },
        )?;
        let feed_navigation = serde_json::to_string(&settings.navigation).unwrap_or_else(|err| {
            tracing::error!(?err, "failed to serialize feed navigation settings");
            "{}".into()
        });
        upsert("feed_navigation", &feed_navigation)?;
        let site_navigation =
            serde_json::to_string(&settings.site_navigation).unwrap_or_else(|err| {
                tracing::error!(?err, "failed to serialize site navigation settings");
                "{}".into()
            });
        upsert("site_navigation", &site_navigation)?;
        // Keep the old key populated for one-release rollback compatibility.
        let legacy_navigation = PrimaryNavigationSettings {
            trending: settings.navigation.trending,
            forums: settings.navigation.forums,
            latest: settings.navigation.latest,
            unanswered: settings.navigation.unanswered,
            top: settings.navigation.top,
            guides: settings.navigation.guides,
            custom_links: settings.site_navigation.custom_links.clone(),
        };
        let legacy_navigation = serde_json::to_string(&legacy_navigation).unwrap_or_default();
        upsert("primary_navigation", &legacy_navigation)?;
        record_audit_log(
            &conn,
            actor_id,
            "update_settings",
            "settings",
            0,
            settings.forum_name.trim(),
        )?;
        Ok(())
    }

    pub fn registration_open(&self) -> bool {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'registration_open'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|v| v != "0")
            .unwrap_or(true)
    }

    pub fn new_account_cooldown_remaining_secs(&self, user_id: i64) -> Option<i64> {
        let conn = self.conn.lock().unwrap();
        let cooldown_mins: i64 = conn
            .query_row(
                "SELECT value FROM forum_settings WHERE key = 'new_account_cooldown_mins'",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        if cooldown_mins <= 0 {
            return None;
        }
        let row: rusqlite::Result<(i64, i64, String)> = conn.query_row(
            "SELECT is_admin, COALESCE(is_moderator, 0), created_at FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        let Ok((is_admin, is_mod, created_raw)) = row else {
            return None;
        };
        if is_admin == 1 || is_mod == 1 {
            return None;
        }
        let created = DateTime::parse_from_rfc3339(&created_raw)
            .ok()?
            .with_timezone(&Utc);
        let elapsed = (Utc::now() - created).num_seconds();
        let required = cooldown_mins * 60;
        if elapsed < required {
            Some(required - elapsed)
        } else {
            None
        }
    }

    pub fn posting_mute_remaining_secs(&self, user_id: i64) -> Option<i64> {
        let conn = self.conn.lock().unwrap();
        let expires: Option<String> = conn
            .query_row(
                "SELECT expires_at FROM user_mutes WHERE user_id=?1",
                params![user_id],
                |r| r.get(0),
            )
            .ok();
        let expires = DateTime::parse_from_rfc3339(expires.as_deref()?).ok()?;
        let seconds = (expires.with_timezone(&Utc) - Utc::now()).num_seconds();
        (seconds > 0).then_some(seconds)
    }
}

pub(super) fn split_thread_tags(raw: &str) -> Vec<String> {
    raw.split('\u{1f}')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn record_audit_log(
    conn: &Connection,
    actor_id: i64,
    action: &str,
    target_type: &str,
    target_id: i64,
    details: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO moderation_logs (actor_id, action, target_type, target_id, details, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            actor_id,
            action,
            target_type,
            target_id,
            details,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(())
}

pub(super) fn parse_age_hours(rfc3339: &str, now: DateTime<Utc>) -> f64 {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| (now - dt.with_timezone(&Utc)).num_minutes().max(1) as f64 / 60.0)
        .unwrap_or(24.0)
}

pub(super) fn db_language(conn: &Connection) -> String {
    conn.query_row(
        "SELECT value FROM forum_settings WHERE key = 'forum_language'",
        [],
        |r| r.get(0),
    )
    .unwrap_or_else(|_| "en".to_string())
}
