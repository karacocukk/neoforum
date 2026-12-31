use super::{require_admin_post, require_admin_session, resolve_error_text, resolve_notice_text};
use crate::{
    db::TagMetadata,
    models::{classify_prefix_tone, ThreadSummary},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::{IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
pub(crate) struct AdminTagForm {
    pub(crate) action: Option<String>,
    pub(crate) original_tag: Option<String>,
    pub(crate) tag: String,
    pub(crate) description: Option<String>,
    pub(crate) color: Option<String>,
    pub(crate) csrf_token: String,
}

fn tone_hex(tone: &str) -> &'static str {
    match tone {
        "sky" => "#184a7c",
        "indigo" => "#293e88",
        "teal" => "#145543",
        "amber" => "#7a4809",
        "rose" => "#882533",
        _ => "#284160",
    }
}

fn contrast_text(color: &str) -> &'static str {
    let value = color.trim().trim_start_matches('#');
    if value.len() != 6 {
        return "#142942";
    }
    let Ok(red) = u8::from_str_radix(&value[0..2], 16) else {
        return "#142942";
    };
    let Ok(green) = u8::from_str_radix(&value[2..4], 16) else {
        return "#142942";
    };
    let Ok(blue) = u8::from_str_radix(&value[4..6], 16) else {
        return "#142942";
    };
    let luminance = (u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114) / 1000;
    if luminance > 155 {
        "#142942"
    } else {
        "#ffffff"
    }
}

fn build_rows(
    threads: &[ThreadSummary],
    metadata: &HashMap<String, TagMetadata>,
) -> Vec<AdminTagRow> {
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for thread in threads {
        let mut seen = HashSet::new();
        for tag in thread
            .prefix
            .as_deref()
            .into_iter()
            .chain(thread.tags.iter().map(String::as_str))
        {
            let tag = tag.trim();
            if tag.is_empty() {
                continue;
            }
            let key = tag.to_lowercase();
            if !seen.insert(key.clone()) {
                continue;
            }
            counts.entry(key).or_insert_with(|| (tag.to_string(), 0)).1 += 1;
        }
    }

    let keys: HashSet<String> = counts.keys().chain(metadata.keys()).cloned().collect();
    let mut rows: Vec<AdminTagRow> = keys
        .into_iter()
        .map(|key| {
            let meta = metadata.get(&key);
            let (name, count) = counts.get(&key).cloned().unwrap_or_else(|| {
                (
                    meta.map(|value| value.name.clone())
                        .unwrap_or_else(|| key.clone()),
                    0,
                )
            });
            let tone = classify_prefix_tone(&name).to_string();
            let color = meta
                .map(|value| value.color.clone())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| tone_hex(&tone).to_string());
            let description = meta
                .map(|value| value.description.clone())
                .unwrap_or_default();
            AdminTagRow {
                name,
                count,
                color: color.clone(),
                text_color: contrast_text(&color).to_string(),
                description,
            }
        })
        .collect();
    rows.sort_by_key(|row| row.name.to_lowercase());
    rows
}

fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.chars().count() <= 32 && !tag.chars().any(char::is_control)
}

fn valid_color(color: &str) -> bool {
    color.is_empty()
        || (color.len() == 7
            && color.starts_with('#')
            && color[1..].chars().all(|c| c.is_ascii_hexdigit()))
}

pub(crate) async fn admin_tags_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(value) => value,
        Err(response) => return *response,
    };
    let ui = ui_text(&state);
    let actor = ctx.actor();
    let threads = match state.db.list_new_posts_for(actor) {
        Ok(threads) => threads,
        Err(err) => return db_error_response(&state, err, "list_admin_tags"),
    };
    let metadata = state.db.tag_metadata().unwrap_or_default();
    let settings = state.db.forum_extended_settings();
    let logo_url = if settings.logo_url.is_empty() {
        String::new()
    } else {
        state.url(&settings.logo_url)
    };
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|metrics| metrics.open_reports + metrics.pending_approvals)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminTagsTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "forums_tags".into(),
        site_name: settings.forum_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        tags: build_rows(&threads, &metadata),
    })
}

pub(crate) async fn admin_tags_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<AdminTagForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(ctx) => ctx,
        Err(response) => return *response,
    };
    let action = form.action.as_deref().unwrap_or("update");
    let tag = form.tag.trim();
    let original_tag = form
        .original_tag
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(tag);
    let description = form.description.unwrap_or_default().trim().to_string();
    let color = form.color.unwrap_or_default().trim().to_string();
    if !valid_tag(tag)
        || !valid_tag(original_tag)
        || description.chars().count() > 500
        || description
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        || !valid_color(&color)
    {
        return Redirect::to(&state.url("/admin/settings/tags?err=tag_invalid")).into_response();
    }

    if action == "delete" {
        return match state.db.delete_tag(ctx.user_id, original_tag) {
            Ok(()) => {
                Redirect::to(&state.url("/admin/settings/tags?notice=tag_deleted")).into_response()
            }
            Err(err) => db_error_response(&state, err, "delete_tag"),
        };
    }

    if action == "create" {
        match state.db.tag_exists(tag) {
            Ok(true) => {
                return Redirect::to(&state.url("/admin/settings/tags?err=tag_exists"))
                    .into_response()
            }
            Ok(false) => {}
            Err(err) => return db_error_response(&state, err, "tag_exists"),
        }
        return match state
            .db
            .set_tag_metadata(ctx.user_id, tag, &description, &color)
        {
            Ok(()) => {
                Redirect::to(&state.url("/admin/settings/tags?notice=tag_saved")).into_response()
            }
            Err(err) => db_error_response(&state, err, "create_tag"),
        };
    }

    if original_tag != tag {
        if !original_tag.eq_ignore_ascii_case(tag) {
            match state.db.tag_exists(tag) {
                Ok(true) => {
                    return Redirect::to(&state.url("/admin/settings/tags?err=tag_exists"))
                        .into_response()
                }
                Ok(false) => {}
                Err(err) => return db_error_response(&state, err, "tag_exists"),
            }
        }
        return match state
            .db
            .rename_tag(ctx.user_id, original_tag, tag, &description, &color)
        {
            Ok(()) => {
                Redirect::to(&state.url("/admin/settings/tags?notice=tag_saved")).into_response()
            }
            Err(err) => db_error_response(&state, err, "rename_tag"),
        };
    }

    match state
        .db
        .set_tag_metadata(ctx.user_id, tag, &description, &color)
    {
        Ok(()) => Redirect::to(&state.url("/admin/settings/tags?notice=tag_saved")).into_response(),
        Err(err) => db_error_response(&state, err, "update_tag"),
    }
}
