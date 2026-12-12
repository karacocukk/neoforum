use super::{require_admin_post, require_admin_session, resolve_error_text, resolve_notice_text};
use crate::{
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
    pub(crate) tag: String,
    pub(crate) description: Option<String>,
    pub(crate) csrf_token: String,
}

fn build_rows(
    threads: &[ThreadSummary],
    descriptions: &HashMap<String, String>,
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
    let mut rows: Vec<AdminTagRow> = counts
        .into_values()
        .map(|(name, count)| AdminTagRow {
            description: descriptions
                .get(&name.to_lowercase())
                .cloned()
                .unwrap_or_default(),
            tone: classify_prefix_tone(&name).to_string(),
            name,
            count,
        })
        .collect();
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    rows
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
    let descriptions = state.db.tag_descriptions().unwrap_or_default();
    let settings = state.db.forum_extended_settings();
    let logo_url = if settings.logo_url.is_empty() {
        String::new()
    } else {
        state.url(&settings.logo_url)
    };
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|metrics| metrics.open_reports)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminTagsTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "settings".into(),
        site_name: settings.forum_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        tags: build_rows(&threads, &descriptions),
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
    let tag = form.tag.trim();
    let description = form.description.unwrap_or_default().trim().to_string();
    if tag.is_empty()
        || tag.chars().count() > 32
        || description.chars().count() > 500
        || tag.chars().any(char::is_control)
        || description
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Redirect::to(&state.url("/admin/settings/tags?err=tag_invalid")).into_response();
    }
    match state.db.set_tag_description(ctx.user_id, tag, &description) {
        Ok(()) => Redirect::to(&state.url("/admin/settings/tags?notice=tag_saved")).into_response(),
        Err(err) => db_error_response(&state, err, "set_tag_description"),
    }
}
