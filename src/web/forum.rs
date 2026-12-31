use crate::{
    i18n::UiText,
    mail::resolve_public_base_url,
    models::{classify_prefix_tone, Category, Pagination, ThreadSummary},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{OriginalUri, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub(crate) const THREADS_PER_PAGE: usize = 25;
pub(crate) const POSTS_PER_PAGE: usize = 20;
const MAX_TAG_CHARS: usize = 32;
const TAG_INDEX_THREAD_LIMIT: usize = 5;
const FORUM_SECTION_THREAD_LIMIT: usize = 8;

fn build_forum_thread_sections(
    forums: impl IntoIterator<Item = Category>,
    threads: &[ThreadSummary],
) -> Vec<ForumThreadSection> {
    forums
        .into_iter()
        .filter(|forum| !forum.is_category())
        .map(|forum| {
            let forum_threads = if forum.is_forum() {
                threads
                    .iter()
                    .filter(|thread| thread.category_id == forum.id)
                    .take(FORUM_SECTION_THREAD_LIMIT)
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            ForumThreadSection {
                forum,
                threads: forum_threads,
            }
        })
        .collect()
}

pub(crate) fn not_found_response(
    state: &AppState,
    chrome: PageChrome,
    heading: impl Into<String>,
    start: Instant,
) -> Response {
    let stats = default_stats(&state.db);
    let message = chrome.ui.not_found_message.clone();
    render_html_status(
        StatusCode::NOT_FOUND,
        NotFoundTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: String::new(),
            heading: heading.into(),
            message,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn not_found_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let heading = chrome.ui.not_found_title.clone();
    not_found_response(&state, chrome, heading, start)
}

fn apply_unread_flags(
    state: &AppState,
    user_id: Option<i64>,
    actor: crate::permissions::Actor,
    threads: &mut [ThreadSummary],
) {
    let Some(user_id) = user_id else {
        return;
    };
    if let Ok(unread) = state.db.unread_thread_ids(user_id, actor) {
        for thread in threads {
            thread.is_unread = unread.contains(&thread.id);
        }
    }
}

fn paginate_vec<T>(
    items: Vec<T>,
    requested_page: Option<usize>,
    per_page: usize,
    base_url: impl Into<String>,
    query_extra: impl Into<String>,
) -> (Vec<T>, Pagination) {
    let pagination =
        Pagination::build(requested_page, items.len(), per_page, base_url, query_extra);
    let offset = pagination.offset(per_page);
    let page_items = items.into_iter().skip(offset).take(per_page).collect();
    (page_items, pagination)
}

fn category_breadcrumb_path(categories: &[Category], category_id: i64) -> Vec<Category> {
    let mut path = Vec::new();
    let mut current = categories
        .iter()
        .find(|category| category.id == category_id);
    for _ in 0..32 {
        let Some(category) = current else {
            break;
        };
        path.push(category.clone());
        current = category
            .parent_id
            .and_then(|parent_id| categories.iter().find(|parent| parent.id == parent_id));
    }
    path.reverse();
    path
}

fn encode_query_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn compose_document_title(title: &str, site_name: &str) -> String {
    format!("{} | {}", title.trim(), site_name.trim())
}

fn compose_paginated_document_title(
    title: &str,
    site_name: &str,
    page: usize,
    page_label: &str,
) -> String {
    if page > 1 {
        format!(
            "{} - {} {} | {}",
            title.trim(),
            page_label.trim(),
            page,
            site_name.trim()
        )
    } else {
        compose_document_title(title, site_name)
    }
}

struct PageSeo {
    canonical_url: String,
    meta_description: String,
    og_image_url: String,
    is_homepage: bool,
    website_schema_json: String,
    breadcrumb_schema_json: String,
}

struct PageSeoInput<'a> {
    page_url: &'a str,
    description: &'a str,
    fallback_description: &'a str,
    logo_url: &'a str,
    category: Option<&'a crate::models::Category>,
    homepage: bool,
    site_name: &'a str,
    ui: &'a crate::i18n::UiText,
}

fn seo_public_base_url(state: &AppState, headers: &HeaderMap) -> String {
    let configured = state.db.mail_settings().site_base_url;
    let mut base = resolve_public_base_url(&configured, headers, &state.base_path);
    let configured = configured.trim().trim_end_matches('/');
    if !state.base_path.is_empty()
        && (configured.starts_with("https://") || configured.starts_with("http://"))
        && !configured.ends_with(&state.base_path)
    {
        base.push_str(&state.base_path);
    }
    base.trim_end_matches('/').to_string()
}

pub(crate) fn seo_public_origin_url(state: &AppState, headers: &HeaderMap) -> String {
    let public_base = seo_public_base_url(state, headers);
    if state.base_path.is_empty() {
        public_base
    } else {
        public_base
            .strip_suffix(&state.base_path)
            .unwrap_or(&public_base)
            .to_string()
    }
}

fn absolute_asset_url(public_base: &str, asset: &str, base_path: &str) -> String {
    if asset.starts_with("https://") || asset.starts_with("http://") {
        return crate::markdown::version_local_asset_image_url(asset, base_path, public_base);
    }
    if asset.starts_with("//") {
        let absolute = format!("https:{asset}");
        return crate::markdown::version_local_asset_image_url(&absolute, base_path, public_base);
    }
    let origin = if base_path.is_empty() {
        public_base
    } else {
        public_base.strip_suffix(base_path).unwrap_or(public_base)
    };
    if asset.starts_with('/') {
        let path = if !base_path.is_empty()
            && asset != base_path
            && !asset.strip_prefix(base_path).is_some_and(|rest| {
                rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#')
            }) {
            format!("{base_path}{asset}")
        } else {
            asset.to_string()
        };
        let absolute = format!("{origin}{path}");
        crate::markdown::version_local_asset_image_url(&absolute, base_path, public_base)
    } else {
        let absolute = format!("{}/{asset}", public_base.trim_end_matches('/'));
        crate::markdown::version_local_asset_image_url(&absolute, base_path, public_base)
    }
}

fn canonical_page_url(state: &AppState, headers: &HeaderMap, page_url: &str) -> String {
    let public_base = seo_public_base_url(state, headers);
    let path = if state.base_path.is_empty() {
        page_url
    } else {
        page_url.strip_prefix(&state.base_path).unwrap_or(page_url)
    };
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    format!("{public_base}{path}")
}

fn truncate_description(value: &str, max_chars: usize) -> String {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let content_limit = max_chars.saturating_sub(3);
    let cut: String = collapsed.chars().take(content_limit).collect();
    let cut = cut
        .rfind(char::is_whitespace)
        .filter(|index| *index > content_limit / 2)
        .map(|index| &cut[..index])
        .unwrap_or(&cut);
    format!("{}...", cut.trim_end())
}

fn all_image_sources(html: &str) -> Vec<String> {
    let mut images = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<img ") {
        rest = &rest[start..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        if let Some(value) = tag
            .split_once("src=\"")
            .and_then(|(_, after)| after.split_once('"'))
            .map(|(src, _)| src.replace("&amp;", "&"))
            .filter(|src| !src.trim().is_empty())
        {
            if !images.contains(&value) {
                images.push(value);
            }
        }
        rest = &rest[end + 1..];
    }
    images
}

fn schema_image_value(images: &[String]) -> Option<serde_json::Value> {
    match images {
        [] => None,
        [single] => Some(serde_json::json!(single)),
        many => Some(serde_json::json!(many)),
    }
}

fn json_ld(value: serde_json::Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

fn breadcrumb_schema(items: Vec<(String, String)>) -> String {
    json_ld(serde_json::json!({
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        "itemListElement": items.into_iter().enumerate().map(|(index, (name, url))| {
            serde_json::json!({
                "@type": "ListItem",
                "position": index + 1,
                "name": name,
                "item": url
            })
        }).collect::<Vec<_>>()
    }))
}

fn website_schema(public_base: &str, site_name: &str) -> String {
    let site_url = format!("{}/", public_base.trim_end_matches('/'));
    json_ld(serde_json::json!({
        "@context": "https://schema.org",
        "@type": "WebSite",
        "name": site_name,
        "url": site_url,
        "potentialAction": {
            "@type": "SearchAction",
            "target": format!("{}/search?q={{search_term_string}}", public_base.trim_end_matches('/')),
            "query-input": "required name=search_term_string"
        }
    }))
}

fn page_seo(state: &AppState, headers: &HeaderMap, input: PageSeoInput<'_>) -> PageSeo {
    let PageSeoInput {
        page_url,
        description,
        fallback_description,
        logo_url,
        category,
        homepage,
        site_name,
        ui,
    } = input;
    let public_base = seo_public_base_url(state, headers);
    let canonical_url = canonical_page_url(state, headers, page_url);
    let description = if description.trim().is_empty() {
        fallback_description
    } else {
        description
    };
    let description = if description.trim().is_empty() {
        site_name
    } else {
        description
    };
    let meta_description = truncate_description(description, 155);
    let logo = if logo_url.is_empty() {
        state.url("/static/img/neoforum-icon.png")
    } else {
        logo_url.to_string()
    };
    let og_image_url = absolute_asset_url(&public_base, &logo, &state.base_path);

    let breadcrumb_schema_json = category
        .map(|category| {
            breadcrumb_schema(vec![
                (
                    ui.nav_forums.clone(),
                    canonical_page_url(state, headers, &state.url("/")),
                ),
                (
                    ui.nav_forum_list.clone(),
                    canonical_page_url(state, headers, &state.url("/forums")),
                ),
                (
                    category.name.clone(),
                    canonical_page_url(state, headers, &category.href(&state.base_path)),
                ),
            ])
        })
        .unwrap_or_default();

    let website_schema_json = if homepage {
        website_schema(&public_base, site_name)
    } else {
        String::new()
    };

    PageSeo {
        canonical_url,
        meta_description,
        og_image_url,
        is_homepage: homepage,
        website_schema_json,
        breadcrumb_schema_json,
    }
}

pub(crate) async fn home_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let settings = state.db.forum_extended_settings();
    let ui = ui_text(&state);
    let fallback_title = if settings.homepage_content == "forums" {
        ui.nav_forum_list
    } else {
        ui.latest_page_title
    };
    let title_prefix = if settings.homepage_title.trim().is_empty() {
        fallback_title
    } else {
        settings.homepage_title
    };
    let (site_name, _) = branded(&state);
    let document_title = compose_document_title(&title_prefix, &site_name);

    if settings.homepage_content == "forums" {
        forum_list_page_with_title(state, headers, document_title).await
    } else {
        let pagination_base_url = state.url("/");
        index_trending_with_title(state, q, headers, Some(document_title), pagination_base_url)
            .await
    }
}

pub(crate) async fn index_trending(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let pagination_base_url = state.url("/trending");
    index_trending_with_title(state, q, headers, None, pagination_base_url).await
}

async fn index_trending_with_title(
    state: AppState,
    q: PageQuery,
    headers: HeaderMap,
    title_override: Option<String>,
    pagination_base_url: String,
) -> Response {
    let start = Instant::now();
    let mut chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let mut all_threads = match state.db.list_trending_for(None, actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_trending"),
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        pagination_base_url,
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let page_title = chrome.ui.latest_page_title.clone();
    let is_homepage = title_override.is_some();
    chrome.ui.nav_force_trending = is_homepage;
    chrome.ui.site_home_active = is_homepage;
    let base_document_title =
        title_override.unwrap_or_else(|| compose_document_title(&page_title, &chrome.site_name));
    let document_title = if pagination.current_page > 1 {
        format!("{base_document_title} (Page {})", pagination.current_page)
    } else {
        base_document_title
    };
    let page_subtitle = chrome.ui.latest_page_subtitle.clone();
    let meta_desc_source = if is_homepage && !stats.site_tagline.trim().is_empty() {
        &stats.site_tagline
    } else {
        &page_subtitle
    };
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: meta_desc_source,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: is_homepage,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "trending".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn new_posts_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let mut all_threads = match state.db.list_new_posts_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_new_posts"),
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/new-posts"),
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let page_title = chrome.ui.new_posts_page_title.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let page_subtitle = chrome.ui.new_posts_page_subtitle.clone();
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "new_posts".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

fn tags_index_page(
    state: &AppState,
    chrome: PageChrome,
    headers: HeaderMap,
    start: Instant,
) -> Response {
    let actor = chrome.session.actor();
    let all_threads = match state.db.list_new_posts_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(state, err, "list_tags_index"),
    };
    let descriptions = state.db.tag_metadata().unwrap_or_default();

    let mut buckets: HashMap<String, (String, usize, Vec<ThreadSummary>)> = HashMap::new();
    for thread in &all_threads {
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
            let bucket = buckets
                .entry(key)
                .or_insert_with(|| (tag.to_string(), 0, Vec::new()));
            bucket.1 += 1;
            if bucket.2.len() < TAG_INDEX_THREAD_LIMIT {
                bucket.2.push(thread.clone());
            }
        }
    }

    let mut tags: Vec<TagIndexSection> = buckets
        .into_values()
        .map(|(name, count, threads)| TagIndexSection {
            url: crate::prefix_url(
                &chrome.base_path,
                &format!("/tags?tag={}", crate::models::encode_tag_component(&name)),
            ),
            tone: classify_prefix_tone(&name).to_string(),
            color: descriptions
                .get(&name.to_lowercase())
                .map(|metadata| metadata.color.clone())
                .unwrap_or_default(),
            description: descriptions
                .get(&name.to_lowercase())
                .map(|metadata| metadata.description.clone())
                .unwrap_or_default(),
            has_more: count > threads.len(),
            name,
            count,
            threads,
        })
        .collect();
    for (key, metadata) in &descriptions {
        if tags
            .iter()
            .any(|section| section.name.eq_ignore_ascii_case(key))
        {
            continue;
        }
        tags.push(TagIndexSection {
            url: crate::prefix_url(
                &chrome.base_path,
                &format!(
                    "/tags?tag={}",
                    crate::models::encode_tag_component(&metadata.name)
                ),
            ),
            tone: classify_prefix_tone(&metadata.name).to_string(),
            color: metadata.color.clone(),
            description: metadata.description.clone(),
            has_more: false,
            name: metadata.name.clone(),
            count: 0,
            threads: Vec::new(),
        });
    }
    tags.sort_by_key(|tag| tag.name.to_lowercase());

    let stats = default_stats(&state.db);
    let page_title = chrome.ui.tags_page_title.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let page_subtitle = chrome.ui.tags_page_subtitle.clone();
    let seo = page_seo(
        state,
        &headers,
        PageSeoInput {
            page_url: &state.url("/tags"),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    let breadcrumb_schema_json = breadcrumb_schema(vec![
        (
            chrome.ui.nav_forums.clone(),
            canonical_page_url(state, &headers, &state.url("/")),
        ),
        (
            chrome.ui.tags_page_title.clone(),
            canonical_page_url(state, &headers, &state.url("/tags")),
        ),
    ]);

    render_html_with_nonce(!breadcrumb_schema_json.is_empty(), |csp_nonce| {
        TagsIndexTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "tags".into(),
            document_title,
            canonical_url: seo.canonical_url,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            breadcrumb_schema_json,
            csp_nonce,
            tags,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        }
    })
}

pub(crate) async fn tag_page(
    State(state): State<AppState>,
    Query(q): Query<TagPageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let Some(tag) = q
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty() && tag.chars().count() <= MAX_TAG_CHARS)
    else {
        return tags_index_page(&state, chrome, headers, start);
    };
    let tag = tag.to_string();

    let mut all_threads = match state.db.list_new_posts_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_tagged_threads"),
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    all_threads.retain(|thread| {
        thread
            .tags
            .iter()
            .any(|thread_tag| thread_tag.eq_ignore_ascii_case(&tag))
            || thread
                .prefix
                .as_deref()
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&tag))
    });
    let query_extra = format!("tag={}", encode_query_component(&tag));
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/tags"),
        query_extra,
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let tag_description = state
        .db
        .tag_metadata()
        .ok()
        .and_then(|metadata| metadata.get(&tag.to_lowercase()).cloned())
        .map(|metadata| metadata.description)
        .unwrap_or_default();
    let page_title = format!("{}: {}", chrome.ui.tags_page_title, tag);
    let document_title = compose_paginated_document_title(
        &page_title,
        &chrome.site_name,
        pagination.current_page,
        &chrome.ui.page_label,
    );
    let mut seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &tag_description,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    let tag_url = format!(
        "{}?tag={}",
        state.url("/tags"),
        encode_query_component(&tag)
    );
    seo.breadcrumb_schema_json = breadcrumb_schema(vec![
        (
            chrome.ui.nav_forums.clone(),
            canonical_page_url(&state, &headers, &state.url("/")),
        ),
        (
            chrome.ui.tags_page_title.clone(),
            canonical_page_url(&state, &headers, &state.url("/tags")),
        ),
        (tag.clone(), canonical_page_url(&state, &headers, &tag_url)),
    ]);

    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "tags".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: Some(tag),
            tag_description,
            can_post_in_category: false,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn unanswered_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let mut all_threads = match state.db.list_unanswered_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_unanswered"),
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/unanswered"),
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let page_title = chrome.ui.unanswered_page_title.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let page_subtitle = chrome.ui.unanswered_page_subtitle.clone();
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "unanswered".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn followed_threads_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let Some(user_id) = chrome.session.user_id else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let actor = chrome.session.actor();
    let mut all_threads = match state.db.list_followed_threads(user_id, actor) {
        Ok(rows) => rows,
        Err(err) => return db_error_response(&state, err, "list_followed_threads"),
    };
    apply_unread_flags(&state, Some(user_id), actor, &mut all_threads);
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/followed"),
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(rows) => rows,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let page_title = chrome.ui.followed_title.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let page_subtitle = chrome.ui.followed_subtitle.clone();
    let stats = default_stats(&state.db);
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "followed".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn popular_threads_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let mut all_threads = match state.db.list_popular_for(actor) {
        Ok(rows) => rows,
        Err(err) => return db_error_response(&state, err, "list_popular"),
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/popular"),
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(rows) => rows,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let page_title = chrome.ui.popular_title.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let page_subtitle = chrome.ui.popular_subtitle.clone();
    let stats = default_stats(&state.db);
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "popular".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn legacy_guides_redirect(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let mut location = state.url("/guides");
    if let Some(query) = uri.query() {
        location.push('?');
        location.push_str(query);
    }

    let location = match HeaderValue::from_str(&location) {
        Ok(location) => location,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let mut response = StatusCode::MOVED_PERMANENTLY.into_response();
    response.headers_mut().insert(header::LOCATION, location);
    response
}

pub(crate) async fn guides_page(
    State(state): State<AppState>,
    Query(q): Query<PageQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let all_threads = match state.db.list_guides_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_guides"),
    };
    let (threads, pagination) = paginate_vec(
        all_threads,
        q.page,
        THREADS_PER_PAGE,
        state.url("/guides"),
        "",
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let page_subtitle = chrome.ui.guides_page_subtitle.clone();
    let page_title = chrome.ui.nav_guides.clone();
    let document_title = compose_document_title(&page_title, &chrome.site_name);
    let seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &pagination.page_url(pagination.current_page),
            description: &page_subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "guides".into(),
            page_title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex: false,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: None,
            category_path: Vec::new(),
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category: true,
            child_nodes: Vec::new(),
            forum_filter: ForumFilterPanel::default(),
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn forum_list_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    forum_list_page_with_title(state, headers, String::new()).await
}

async fn forum_list_page_with_title(
    state: AppState,
    headers: HeaderMap,
    title_override: String,
) -> Response {
    let start = Instant::now();
    let mut chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let groups = match state.db.list_forum_groups_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_forum_groups"),
    };
    let stats = default_stats(&state.db);
    let is_homepage = !title_override.is_empty();
    chrome.ui.nav_force_forums = is_homepage;
    chrome.ui.site_home_active = is_homepage;
    let document_title = if title_override.is_empty() {
        compose_document_title(&chrome.ui.nav_forum_list, &chrome.site_name)
    } else {
        title_override
    };
    let local_url = if is_homepage {
        state.url("/")
    } else {
        state.url("/forums")
    };
    let mut seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &local_url,
            description: &stats.site_tagline,
            fallback_description: &chrome.ui.browse_forums_hint,
            logo_url: &chrome.logo_url,
            category: None,
            homepage: is_homepage,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    seo.breadcrumb_schema_json = if is_homepage {
        breadcrumb_schema(vec![(
            chrome.ui.nav_forum_list.clone(),
            seo.canonical_url.clone(),
        )])
    } else {
        breadcrumb_schema(vec![
            (
                chrome.ui.nav_forums.clone(),
                canonical_page_url(&state, &headers, &state.url("/")),
            ),
            (chrome.ui.nav_forum_list.clone(), seo.canonical_url.clone()),
        ])
    };
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| ForumsTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "forums".into(),
            document_title,
            canonical_url: seo.canonical_url,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            groups,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) fn parse_dot_id(slug_id: &str) -> i64 {
    slug_id
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

pub(crate) fn thread_redirect_url(
    slug: &str,
    id: i64,
    view: Option<&str>,
    page: Option<usize>,
) -> String {
    let mut query_parts = Vec::new();
    if view == Some("reaction_score") {
        query_parts.push("view=reaction_score".to_string());
    }
    if let Some(p) = page.filter(|p| *p > 1) {
        query_parts.push(format!("page={p}"));
    }
    if query_parts.is_empty() {
        format!("/threads/{}.{}/", slug, id)
    } else {
        format!("/threads/{}.{}/?{}", slug, id, query_parts.join("&"))
    }
}

pub(crate) async fn category_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let cat_id = parse_dot_id(&slug_id);
    let cat_res = if cat_id > 0 {
        state.db.get_category_by_id(cat_id)
    } else {
        state.db.get_category_by_slug(&slug_id)
    };
    let cat = match cat_res {
        Ok(Some(cat)) => cat,
        Ok(None) => {
            let heading = chrome.ui.error_category_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "category_lookup"),
    };
    if !state.db.can_view_category(cat.id, actor).unwrap_or(false) {
        if actor.user_id.is_none() && cat.view_access == "members" {
            return Redirect::to(&state.url("/login")).into_response();
        }
        let heading = chrome.ui.error_category_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    Redirect::permanent(&state.url(&cat.url())).into_response()
}

pub(crate) async fn legacy_category_redirect(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let cat = match state.db.get_category_by_slug(&slug) {
        Ok(Some(cat)) => cat,
        Ok(None) => {
            let heading = chrome.ui.error_category_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "legacy_category_lookup"),
    };
    if !state.db.can_view_category(cat.id, actor).unwrap_or(false) {
        let heading = chrome.ui.error_category_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    Redirect::permanent(&state.url(&cat.url())).into_response()
}

fn build_category_filter_query(sort: &str, prefix: &str, status: &str) -> String {
    let mut parts = Vec::new();
    if !prefix.is_empty() {
        parts.push(format!("prefix={}", encode_query_component(prefix)));
    }
    if !status.is_empty() {
        parts.push(format!("status={}", encode_query_component(status)));
    }
    if !sort.is_empty() && sort != "latest" {
        parts.push(format!("sort={}", encode_query_component(sort)));
    }
    parts.join("&")
}

fn build_category_filter_url(base_url: &str, sort: &str, prefix: &str, status: &str) -> String {
    let query = build_category_filter_query(sort, prefix, status);
    if query.is_empty() {
        base_url.to_string()
    } else {
        format!("{base_url}?{query}")
    }
}

fn normalize_category_sort(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim).unwrap_or("") {
        "newest" => "newest",
        "replies" => "replies",
        "views" => "views",
        "reactions" => "reactions",
        _ => "latest",
    }
}

fn normalize_category_status(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim).unwrap_or("") {
        "unanswered" => "unanswered",
        "guides" => "guides",
        "solved" => "solved",
        _ => "",
    }
}

fn build_forum_filter_panel(
    base_url: &str,
    all_threads: &[ThreadSummary],
    active_sort: &str,
    active_prefix: &str,
    active_status: &str,
    ui: &UiText,
) -> ForumFilterPanel {
    let sort_defs = [
        ("latest", ui.filter_sort_latest.as_str()),
        ("newest", ui.filter_sort_newest.as_str()),
        ("replies", ui.filter_sort_replies.as_str()),
        ("views", ui.filter_sort_views.as_str()),
        ("reactions", ui.filter_sort_reactions.as_str()),
    ];
    let sort_options = sort_defs
        .iter()
        .map(|(key, label)| ForumFilterLink {
            label: (*label).to_string(),
            url: build_category_filter_url(base_url, key, active_prefix, active_status),
            active: active_sort == *key,
            count: None,
            tone: None,
        })
        .collect::<Vec<_>>();

    let mut prefix_counts: Vec<(String, usize)> = Vec::new();
    for thread in all_threads {
        let labels: Vec<&str> = if thread.tags.is_empty() {
            thread.prefix.as_deref().into_iter().collect()
        } else {
            thread.tags.iter().map(String::as_str).collect()
        };
        for pfx in labels {
            let pfx = pfx.trim();
            if pfx.is_empty() {
                continue;
            }
            if let Some((_, count)) = prefix_counts
                .iter_mut()
                .find(|(existing, _)| existing.eq_ignore_ascii_case(pfx))
            {
                *count += 1;
            } else {
                prefix_counts.push((pfx.to_string(), 1));
            }
        }
    }
    prefix_counts.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });

    let mut prefix_options = Vec::new();
    if !prefix_counts.is_empty() || !active_prefix.is_empty() {
        prefix_options.push(ForumFilterLink {
            label: ui.filter_all_prefixes.clone(),
            url: build_category_filter_url(base_url, active_sort, "", active_status),
            active: active_prefix.is_empty(),
            count: Some(all_threads.len()),
            tone: None,
        });
        for (pfx, count) in prefix_counts {
            let is_active = !active_prefix.is_empty() && pfx.eq_ignore_ascii_case(active_prefix);
            let tone = classify_prefix_tone(&pfx).to_string();
            prefix_options.push(ForumFilterLink {
                url: build_category_filter_url(base_url, active_sort, &pfx, active_status),
                label: pfx,
                active: is_active,
                count: Some(count),
                tone: Some(tone),
            });
        }
    }

    let unanswered_count = all_threads.iter().filter(|t| t.reply_count == 0).count();
    let solved_count = all_threads.iter().filter(|t| t.is_solved()).count();
    let guides_count = all_threads.iter().filter(|t| t.is_wiki).count();
    let mut status_options = vec![
        ForumFilterLink {
            label: ui.filter_all_threads.clone(),
            url: build_category_filter_url(base_url, active_sort, active_prefix, ""),
            active: active_status.is_empty(),
            count: Some(all_threads.len()),
            tone: None,
        },
        ForumFilterLink {
            label: ui.nav_unanswered.clone(),
            url: build_category_filter_url(base_url, active_sort, active_prefix, "unanswered"),
            active: active_status == "unanswered",
            count: Some(unanswered_count),
            tone: None,
        },
    ];
    if solved_count > 0 || active_status == "solved" {
        status_options.push(ForumFilterLink {
            label: ui.solved_badge.clone(),
            url: build_category_filter_url(base_url, active_sort, active_prefix, "solved"),
            active: active_status == "solved",
            count: Some(solved_count),
            tone: None,
        });
    }
    if guides_count > 0 || active_status == "guides" {
        status_options.push(ForumFilterLink {
            label: ui.nav_guides.clone(),
            url: build_category_filter_url(base_url, active_sort, active_prefix, "guides"),
            active: active_status == "guides",
            count: Some(guides_count),
            tone: None,
        });
    }

    let mut active_chips = Vec::new();
    if !active_prefix.is_empty() {
        active_chips.push(ActiveFilterChip {
            label: format!("{}: {}", ui.filter_prefix_title, active_prefix),
            remove_url: build_category_filter_url(base_url, active_sort, "", active_status),
        });
    }
    if active_status == "unanswered" {
        active_chips.push(ActiveFilterChip {
            label: ui.nav_unanswered.clone(),
            remove_url: build_category_filter_url(base_url, active_sort, active_prefix, ""),
        });
    } else if active_status == "guides" {
        active_chips.push(ActiveFilterChip {
            label: ui.nav_guides.clone(),
            remove_url: build_category_filter_url(base_url, active_sort, active_prefix, ""),
        });
    }
    if active_sort != "latest" {
        let sort_label = sort_defs
            .iter()
            .find(|(k, _)| *k == active_sort)
            .map(|(_, l)| *l)
            .unwrap_or(active_sort);
        active_chips.push(ActiveFilterChip {
            label: format!("{}: {}", ui.filter_sort_by, sort_label),
            remove_url: build_category_filter_url(base_url, "latest", active_prefix, active_status),
        });
    }

    let active_count = active_chips.len();
    ForumFilterPanel {
        enabled: true,
        has_active: active_count > 0,
        active_count,
        reset_url: base_url.to_string(),
        sort_options,
        prefix_options,
        status_options,
        active_chips,
    }
}

pub(crate) async fn category_page(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<CategoryFilterQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let mut chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let cat_id = parse_dot_id(&slug_id);
    let cat_res = if cat_id > 0 {
        state.db.get_category_by_id(cat_id)
    } else {
        state.db.get_category_by_slug(&slug_id)
    };
    let cat = match cat_res {
        Ok(Some(cat)) => cat,
        Ok(None) => {
            let heading = chrome.ui.error_category_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "category_page_lookup"),
    };

    if !state.db.can_view_category(cat.id, actor).unwrap_or(false) {
        if actor.user_id.is_none() && cat.view_access == "members" {
            return Redirect::to(&state.url("/login")).into_response();
        }
        let heading = chrome.ui.error_category_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }

    if cat.is_link() && !cat.link_url.is_empty() {
        return Redirect::temporary(&state.url(&cat.link_url)).into_response();
    }
    chrome.ui.active_category_id = cat.id;
    let expected_segment = format!("{}.{}", cat.slug, cat.id);
    if slug_id != expected_segment {
        return Redirect::permanent(&state.url(&cat.url())).into_response();
    }

    let can_post_in_category = cat.is_forum() && actor.can_write_access(&cat.post_access);
    let child_nodes = state
        .db
        .list_child_nodes_for(cat.id, actor)
        .unwrap_or_default();
    let is_category_node = cat.is_category();
    let mut all_threads = if is_category_node {
        match state.db.list_new_posts_for(actor) {
            Ok(v) => v,
            Err(err) => return db_error_response(&state, err, "category_section_threads"),
        }
    } else {
        match state.db.list_category_threads_for(&cat.slug, actor) {
            Ok(v) => v,
            Err(err) => return db_error_response(&state, err, "category_list_threads"),
        }
    };
    apply_unread_flags(&state, chrome.session.user_id, actor, &mut all_threads);
    let forum_sections = if is_category_node {
        build_forum_thread_sections(child_nodes.iter().cloned(), &all_threads)
    } else {
        Vec::new()
    };

    let active_sort = normalize_category_sort(q.sort.as_deref());
    let active_prefix = q
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 40)
        .unwrap_or("")
        .to_string();
    let active_status = normalize_category_status(q.status.as_deref());
    let category_href = cat.href(&state.base_path);
    let forum_filter = if cat.is_forum() {
        build_forum_filter_panel(
            &category_href,
            &all_threads,
            active_sort,
            &active_prefix,
            active_status,
            &chrome.ui,
        )
    } else {
        ForumFilterPanel::default()
    };

    let mut filtered_threads: Vec<ThreadSummary> = if is_category_node {
        Vec::new()
    } else {
        all_threads
            .into_iter()
            .filter(|thread| {
                let prefix_ok = active_prefix.is_empty()
                    || thread
                        .tags
                        .iter()
                        .any(|tag| tag.trim().eq_ignore_ascii_case(&active_prefix))
                    || thread
                        .prefix
                        .as_deref()
                        .map(str::trim)
                        .is_some_and(|p| p.eq_ignore_ascii_case(&active_prefix));
                let status_ok = match active_status {
                    "unanswered" => thread.reply_count == 0,
                    "solved" => thread.is_solved(),
                    "guides" => thread.is_wiki,
                    _ => true,
                };
                prefix_ok && status_ok
            })
            .collect()
    };

    match active_sort {
        "newest" => filtered_threads.sort_by_key(|thread| std::cmp::Reverse(thread.id)),
        "replies" => filtered_threads.sort_by(|a, b| {
            b.reply_count
                .cmp(&a.reply_count)
                .then_with(|| b.view_count.cmp(&a.view_count))
                .then_with(|| b.id.cmp(&a.id))
        }),
        "views" => filtered_threads.sort_by(|a, b| {
            b.view_count
                .cmp(&a.view_count)
                .then_with(|| b.reply_count.cmp(&a.reply_count))
                .then_with(|| b.id.cmp(&a.id))
        }),
        "reactions" => filtered_threads.sort_by(|a, b| {
            b.reaction_count
                .cmp(&a.reaction_count)
                .then_with(|| b.reply_count.cmp(&a.reply_count))
                .then_with(|| b.id.cmp(&a.id))
        }),
        _ => {}
    }

    let query_extra = build_category_filter_query(active_sort, &active_prefix, active_status);
    let (threads, pagination) = paginate_vec(
        filtered_threads,
        q.page,
        THREADS_PER_PAGE,
        &category_href,
        query_extra,
    );
    let categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_categories"),
    };
    let stats = default_stats(&state.db);
    let title = cat.name.clone();
    let category_path = category_breadcrumb_path(&categories, cat.id);
    let document_title = compose_paginated_document_title(
        &title,
        &chrome.site_name,
        pagination.current_page,
        &chrome.ui.page_label,
    );
    let subtitle = cat.description.clone();
    let canonical_target = if forum_filter.has_active {
        category_href.clone()
    } else {
        pagination.page_url(pagination.current_page)
    };
    let robots_noindex = forum_filter.has_active;
    let mut seo = page_seo(
        &state,
        &headers,
        PageSeoInput {
            page_url: &canonical_target,
            description: &subtitle,
            fallback_description: &stats.site_tagline,
            logo_url: &chrome.logo_url,
            category: Some(&cat),
            homepage: false,
            site_name: &chrome.site_name,
            ui: &chrome.ui,
        },
    );
    let mut breadcrumbs = vec![(
        chrome.ui.nav_forums.clone(),
        canonical_page_url(&state, &headers, &state.url("/")),
    )];
    for ancestor in &category_path {
        breadcrumbs.push((
            ancestor.name.clone(),
            canonical_page_url(&state, &headers, &ancestor.href(&state.base_path)),
        ));
    }
    seo.breadcrumb_schema_json = breadcrumb_schema(breadcrumbs);
    if is_category_node {
        return render_html_with_nonce(!seo.breadcrumb_schema_json.is_empty(), |csp_nonce| {
            CategoryPageTemplate {
                ui: chrome.ui,
                base_path: chrome.base_path,
                active_tab: "forums".into(),
                document_title,
                canonical_url: seo.canonical_url,
                meta_description: seo.meta_description,
                og_image_url: seo.og_image_url,
                breadcrumb_schema_json: seo.breadcrumb_schema_json,
                csp_nonce,
                category: cat,
                category_path,
                forum_sections,
                stats,
                site_name: chrome.site_name,
                logo_url: chrome.logo_url,
                is_admin: chrome.session.is_admin,
                account_name: chrome.session.account_name,
                account_avatar_url: chrome.session.account_avatar_url,
                csrf_token: chrome.session.csrf_token,
                render_us: start.elapsed().as_micros(),
            }
        });
    }
    render_html_with_nonce(
        seo.is_homepage || !seo.breadcrumb_schema_json.is_empty(),
        |csp_nonce| TrendingTemplate {
            ui: chrome.ui,
            base_path: chrome.base_path,
            active_tab: "forums".into(),
            page_title: title,
            document_title,
            canonical_url: seo.canonical_url,
            robots_noindex,
            meta_description: seo.meta_description,
            og_image_url: seo.og_image_url,
            is_homepage: seo.is_homepage,
            website_schema_json: seo.website_schema_json,
            breadcrumb_schema_json: seo.breadcrumb_schema_json,
            csp_nonce,
            active_category: Some(cat),
            category_path,
            tag_filter: None,
            tag_description: String::new(),
            can_post_in_category,
            child_nodes,
            forum_filter,
            threads,
            pagination,
            categories,
            stats,
            site_name: chrome.site_name,
            logo_url: chrome.logo_url,
            is_admin: chrome.session.is_admin,
            account_name: chrome.session.account_name,
            account_avatar_url: chrome.session.account_avatar_url,
            csrf_token: chrome.session.csrf_token,
            render_us: start.elapsed().as_micros(),
        },
    )
}

pub(crate) async fn thread_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let thread_id = parse_dot_id(&slug_id);
    if !state.db.can_view_thread(thread_id, actor).unwrap_or(false) {
        let heading = chrome.ui.error_discussion_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    let (id, slug) = match state.db.get_thread_canonical(thread_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "thread_canonical_lookup"),
    };
    Redirect::permanent(&state.url(&thread_redirect_url(&slug, id, q.view.as_deref(), q.page)))
        .into_response()
}

pub(crate) async fn legacy_thread_redirect(
    State(state): State<AppState>,
    Path(id_slug): Path<String>,
    Query(q): Query<ThreadSortQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let thread_id: i64 = id_slug
        .split('-')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    if !state.db.can_view_thread(thread_id, actor).unwrap_or(false) {
        let heading = chrome.ui.error_discussion_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    let (id, slug) = match state.db.get_thread_canonical(thread_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "legacy_thread_lookup"),
    };
    Redirect::permanent(&state.url(&thread_redirect_url(&slug, id, q.view.as_deref(), q.page)))
        .into_response()
}

pub(crate) async fn thread_page(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let mut chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let thread_id = parse_dot_id(&slug_id);
    let (can_view, can_reply) = match state.db.can_reply_in_thread_for(thread_id, actor) {
        Ok(Some(pair)) => pair,
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "can_reply_in_thread_for"),
    };
    if !can_view {
        let heading = chrome.ui.error_discussion_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    if !actor.can_moderate() && state.db.is_thread_pending(thread_id).ok().flatten() == Some(true) {
        let heading = chrome.ui.error_discussion_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    let (id, canonical_slug) = match state.db.get_thread_canonical(thread_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "thread_canonical_lookup"),
    };

    let expected_segment = format!("{}.{}", canonical_slug, id);
    if slug_id != expected_segment {
        return Redirect::permanent(&state.url(&thread_redirect_url(
            &canonical_slug,
            id,
            q.view.as_deref(),
            q.page,
        )))
        .into_response();
    }

    let sort_by_reactions = q.view.as_deref() == Some("reaction_score");
    let (viewer_hash, visitor_cookie) = if let Some(user_id) = chrome.session.user_id {
        (
            crate::security::hash_viewer_key("user", &user_id.to_string()),
            None,
        )
    } else {
        let token = crate::security::visitor_cookie_token(&headers)
            .unwrap_or_else(crate::security::generate_token);
        (
            crate::security::hash_viewer_key("guest", &token),
            Some(token),
        )
    };
    state
        .view_tracker
        .record_view(id, &viewer_hash, Utc::now().timestamp());
    let (mut thread, all_posts) = match state.db.get_thread_and_posts(id, sort_by_reactions) {
        Ok(Some(v)) => v,
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "get_thread_and_posts"),
    };
    thread.view_count += state.view_tracker.pending_count_for(id);
    chrome.ui.active_category_id = thread.category_id;
    let opening_post = all_posts
        .iter()
        .find(|post| post.is_first_post && !post.is_hidden);
    let opening_post = opening_post.cloned();
    let first_post_images = opening_post
        .as_ref()
        .map(|post| {
            let unquoted = crate::markdown::strip_quote_blocks(&post.body_html);
            let images = all_image_sources(&unquoted);
            if images.is_empty() {
                all_image_sources(&post.body_html)
            } else {
                images
            }
        })
        .unwrap_or_default();
    let opening_post_text = opening_post
        .as_ref()
        .map(|post| {
            let clean = crate::markdown::schema_plain_text_from_html(&post.body_html);
            if !clean.is_empty() {
                clean
            } else if first_post_images.is_empty() {
                post.body_text.trim().to_string()
            } else {
                String::new()
            }
        })
        .unwrap_or_default();
    let mut date_modified = opening_post
        .as_ref()
        .map(|post| post.created_at_raw.clone())
        .unwrap_or_else(|| thread.created_at_raw.clone());
    for post in all_posts.iter().filter(|post| !post.is_hidden) {
        if post.created_at_raw > date_modified {
            date_modified.clone_from(&post.created_at_raw);
        }
        if let Some(edited_at) = &post.edited_at_raw {
            if edited_at > &date_modified {
                date_modified.clone_from(edited_at);
            }
        }
    }
    let move_forums = if actor.can_moderate() {
        let categories = match state.db.list_categories_for(actor) {
            Ok(categories) => categories,
            Err(err) => return db_error_response(&state, err, "list_move_forums"),
        };
        categories
            .iter()
            .filter(|category| category.is_forum() && category.id != thread.category_id)
            .map(|forum| {
                let mut path = vec![forum.name.clone()];
                let mut parent_id = forum.parent_id;
                while let Some(id) = parent_id {
                    let Some(parent) = categories.iter().find(|category| category.id == id) else {
                        break;
                    };
                    path.push(parent.name.clone());
                    parent_id = parent.parent_id;
                }
                path.reverse();
                MoveForumOption {
                    id: forum.id,
                    label: path.join(" / "),
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    if let Some(user_id) = chrome.session.user_id {
        if let Err(err) = state.db.mark_thread_read(user_id, id) {
            return db_error_response(&state, err, "mark_thread_read_on_view");
        }
    }
    let query_extra = if sort_by_reactions {
        "view=reaction_score"
    } else {
        ""
    };
    let visible_reply_count = all_posts
        .iter()
        .filter(|post| !post.is_first_post && !post.is_hidden)
        .count();
    let accepted_post_with_page = thread.accepted_post_id.and_then(|accepted_id| {
        all_posts
            .iter()
            .enumerate()
            .find(|(_, post)| post.id == accepted_id && !post.is_first_post && !post.is_hidden)
            .map(|(index, post)| ((index / POSTS_PER_PAGE) + 1, post.clone()))
    });
    if accepted_post_with_page.is_none() {
        thread.accepted_post_id = None;
    }
    let (mut posts, pagination) = paginate_vec(
        all_posts,
        q.page,
        POSTS_PER_PAGE,
        thread.href(&state.base_path),
        query_extra,
    );
    let stats = default_stats(&state.db);
    let bookmarked = chrome
        .session
        .user_id
        .and_then(|uid| state.db.list_user_bookmarked_post_ids(uid, id).ok())
        .unwrap_or_default();
    let reported = chrome
        .session
        .user_id
        .and_then(|uid| state.db.list_user_reported_post_ids(uid, id).ok())
        .unwrap_or_default();
    let public_origin = seo_public_origin_url(&state, &headers);
    let can_moderate_this_thread = chrome.session.is_admin
        || chrome.session.is_moderator
        || (chrome.session.is_forum_moderator
            && state
                .db
                .user_moderates_thread(chrome.session.user_id.unwrap_or_default(), thread.id)
                .unwrap_or(false));
    let prefix_options = if can_moderate_this_thread {
        let mut options: Vec<PrefixOption> = state
            .db
            .list_tag_names()
            .unwrap_or_default()
            .into_iter()
            .map(|name| PrefixOption {
                selected: thread
                    .prefix
                    .as_deref()
                    .is_some_and(|current| current.eq_ignore_ascii_case(&name)),
                name,
            })
            .collect();
        if let Some(current) = thread.prefix.as_deref() {
            if !options
                .iter()
                .any(|option| option.name.eq_ignore_ascii_case(current))
            {
                options.push(PrefixOption {
                    name: current.to_string(),
                    selected: true,
                });
            }
        }
        options.sort_by_key(|option| option.name.to_lowercase());
        options
    } else {
        Vec::new()
    };
    let can_mark_thread_solution = can_moderate_this_thread
        || (!thread.is_locked
            && !actor.is_banned
            && chrome.session.user_id == Some(thread.author_id));
    for post in &mut posts {
        post.is_bookmarked = bookmarked.contains(&post.id);
        post.is_reported = reported.contains(&post.id);
        post.can_edit =
            can_moderate_this_thread || actor.can_edit_post(post.author_id, thread.is_locked);
        post.can_mark_solution = can_mark_thread_solution && !post.is_first_post && !post.is_hidden;
        post.body_html = crate::markdown::enhance_post_images_for_display(
            &crate::markdown::adjust_link_rel_for_origin(&post.body_html, &public_origin),
            &state.base_path,
            &public_origin,
            &state.uploads_dir,
            post.is_first_post,
        )
        .replace(
            "<blockquote class=\"nf-quote\">",
            "<blockquote class=\"nf-quote\" data-nosnippet>",
        );
    }
    let public_base = seo_public_base_url(&state, &headers);
    let thread_base_url = format!("{}{}", public_base.trim_end_matches('/'), thread.url());
    let canonical_url = if pagination.current_page > 1 {
        format!("{thread_base_url}?page={}", pagination.current_page)
    } else {
        thread_base_url.clone()
    };
    let meta_description = truncate_description(
        if opening_post_text.trim().is_empty() {
            &stats.site_tagline
        } else {
            &opening_post_text
        },
        155,
    );
    let fallback_logo = if chrome.logo_url.is_empty() {
        state.url("/static/img/neoforum-icon.png")
    } else {
        chrome.logo_url.clone()
    };
    let opening_post_images: Vec<String> = first_post_images
        .iter()
        .map(|image| absolute_asset_url(&public_base, image, &state.base_path))
        .collect();
    let og_image_url = opening_post_images
        .first()
        .cloned()
        .unwrap_or_else(|| absolute_asset_url(&public_base, &fallback_logo, &state.base_path));
    let category_canonical_url =
        canonical_page_url(&state, &headers, &state.url(&thread.category_url()));
    let category_path = match state.db.list_categories_for(actor) {
        Ok(categories) => category_breadcrumb_path(&categories, thread.category_id),
        Err(_) => Vec::new(),
    };
    let mut breadcrumbs = vec![(
        chrome.ui.nav_forums.clone(),
        canonical_page_url(&state, &headers, &state.url("/")),
    )];
    for ancestor in &category_path {
        breadcrumbs.push((
            ancestor.name.clone(),
            canonical_page_url(&state, &headers, &ancestor.href(&state.base_path)),
        ));
    }
    breadcrumbs.push((thread.title.clone(), thread_base_url.clone()));
    let breadcrumb_schema_json = breadcrumb_schema(breadcrumbs);
    let encoded_url = encode_query_component(&thread_base_url);
    let encoded_title = encode_query_component(&thread.title);
    let share_links = vec![
        ThreadShareLink {
            kind: "facebook".into(),
            label: chrome.ui.share_facebook.clone(),
            href: format!("https://www.facebook.com/sharer/sharer.php?u={encoded_url}"),
        },
        ThreadShareLink {
            kind: "x".into(),
            label: chrome.ui.share_x.clone(),
            href: format!(
                "https://twitter.com/intent/tweet?url={encoded_url}&text={encoded_title}"
            ),
        },
        ThreadShareLink {
            kind: "bluesky".into(),
            label: chrome.ui.share_bluesky.clone(),
            href: format!("https://bsky.app/intent/compose?text={encoded_title}%20{encoded_url}"),
        },
        ThreadShareLink {
            kind: "linkedin".into(),
            label: chrome.ui.share_linkedin.clone(),
            href: format!("https://www.linkedin.com/sharing/share-offsite/?url={encoded_url}"),
        },
        ThreadShareLink {
            kind: "reddit".into(),
            label: chrome.ui.share_reddit.clone(),
            href: format!("https://www.reddit.com/submit?url={encoded_url}&title={encoded_title}"),
        },
        ThreadShareLink {
            kind: "email".into(),
            label: chrome.ui.share_email.clone(),
            href: format!("mailto:?subject={encoded_title}&body={encoded_url}"),
        },
    ];
    let is_following = chrome
        .session
        .user_id
        .is_some_and(|uid| state.db.is_thread_followed(uid, id).unwrap_or(false));
    let comments = posts
        .iter()
        .filter(|post| !post.is_first_post && !post.is_hidden)
        .filter_map(|post| {
            let unquoted_html = crate::markdown::strip_quote_blocks(&post.body_html);
            let images: Vec<String> = all_image_sources(&unquoted_html)
                .into_iter()
                .map(|image| absolute_asset_url(&public_base, &image, &state.base_path))
                .collect();
            let clean_text = crate::markdown::schema_plain_text_from_html(&post.body_html);
            let text = if !clean_text.is_empty() {
                clean_text
            } else if images.is_empty() {
                post.body_text.trim().to_string()
            } else {
                String::new()
            };
            if text.is_empty() && images.is_empty() {
                return None;
            }
            let comment_url = if pagination.current_page > 1 {
                format!(
                    "{thread_base_url}?page={}#post-{}",
                    pagination.current_page, post.id
                )
            } else {
                format!("{thread_base_url}#post-{}", post.id)
            };
            let mut comment = serde_json::json!({
                "@type": "Comment",
                "@id": &comment_url,
                "url": &comment_url,
                "author": {
                    "@type": "Person",
                    "name": &post.author_name,
                    "url": canonical_page_url(
                        &state,
                        &headers,
                        &state.url(&format!("/u/{}", post.author_name)),
                    )
                },
                "datePublished": &post.created_at_raw,
                "interactionStatistic": {
                    "@type": "InteractionCounter",
                    "interactionType": "https://schema.org/LikeAction",
                    "userInteractionCount": post.total_reactions
                }
            });
            if let Some(edited_at) = post
                .edited_at_raw
                .as_deref()
                .filter(|edited| !edited.is_empty() && *edited != post.created_at_raw)
            {
                comment["dateModified"] = serde_json::json!(edited_at);
            }
            if !text.is_empty() {
                comment["text"] = serde_json::json!(text);
            }
            if let Some(image_value) = schema_image_value(&images) {
                comment["image"] = image_value;
            }
            Some(comment)
        })
        .collect::<Vec<_>>();
    let build_answer_schema =
        |post: &crate::models::PostView, page_num: usize| -> Option<serde_json::Value> {
            let unquoted_html = crate::markdown::strip_quote_blocks(&post.body_html);
            let images: Vec<String> = all_image_sources(&unquoted_html)
                .into_iter()
                .map(|image| absolute_asset_url(&public_base, &image, &state.base_path))
                .collect();
            let clean_text = crate::markdown::schema_plain_text_from_html(&post.body_html);
            let text = if !clean_text.is_empty() {
                clean_text
            } else {
                post.body_text.trim().to_string()
            };
            if text.is_empty() {
                return None;
            }
            let answer_url = if page_num > 1 {
                format!("{thread_base_url}?page={page_num}#post-{}", post.id)
            } else {
                format!("{thread_base_url}#post-{}", post.id)
            };
            let mut answer = serde_json::json!({
                "@type": "Answer",
                "@id": &answer_url,
                "url": &answer_url,
                "text": text,
                "datePublished": &post.created_at_raw,
                "upvoteCount": post.total_reactions,
                "author": {
                    "@type": "Person",
                    "name": &post.author_name,
                    "url": canonical_page_url(
                        &state,
                        &headers,
                        &state.url(&format!("/u/{}", post.author_name)),
                    )
                }
            });
            if let Some(edited_at) = post
                .edited_at_raw
                .as_deref()
                .filter(|edited| !edited.is_empty() && *edited != post.created_at_raw)
            {
                answer["dateModified"] = serde_json::json!(edited_at);
            }
            if let Some(image_value) = schema_image_value(&images) {
                answer["image"] = image_value;
            }
            Some(answer)
        };
    let accepted_answer_schema = accepted_post_with_page
        .as_ref()
        .and_then(|(page_num, post)| build_answer_schema(post, *page_num));
    let schema_json = opening_post.map_or_else(String::new, |opening_post| {
        if let (Some((_, accepted_post)), Some(accepted_answer)) =
            (accepted_post_with_page.as_ref(), accepted_answer_schema)
        {
            let suggested_answers: Vec<serde_json::Value> = posts
                .iter()
                .filter(|post| {
                    !post.is_first_post && !post.is_hidden && post.id != accepted_post.id
                })
                .filter_map(|post| build_answer_schema(post, pagination.current_page))
                .collect();
            let mut question = serde_json::json!({
                "@type": "Question",
                "@id": format!("{thread_base_url}#question"),
                "name": &thread.title,
                "url": &thread_base_url,
                "datePublished": &opening_post.created_at_raw,
                "dateModified": &date_modified,
                "answerCount": visible_reply_count,
                "upvoteCount": thread.reaction_count,
                "author": {
                    "@type": "Person",
                    "name": &opening_post.author_name,
                    "url": canonical_page_url(
                        &state,
                        &headers,
                        &state.url(&format!("/u/{}", opening_post.author_name)),
                    )
                },
                "acceptedAnswer": accepted_answer
            });
            if let Some(question_obj) = question.as_object_mut() {
                if !opening_post_text.trim().is_empty() {
                    question_obj.insert("text".into(), serde_json::json!(&opening_post_text));
                }
                if let Some(image_value) = schema_image_value(&opening_post_images) {
                    question_obj.insert("image".into(), image_value);
                }
                if !suggested_answers.is_empty() {
                    question_obj.insert(
                        "suggestedAnswer".into(),
                        serde_json::json!(suggested_answers),
                    );
                }
            }
            let qa_schema = serde_json::json!({
                "@context": "https://schema.org",
                "@type": "QAPage",
                "@id": &thread_base_url,
                "url": &canonical_url,
                "mainEntity": question
            });
            return json_ld(qa_schema);
        }
        let mut schema = serde_json::json!({
            "@context": "https://schema.org",
            "@type": "DiscussionForumPosting",
            "@id": &thread_base_url,
            "mainEntityOfPage": &canonical_url,
            "headline": &thread.title,
            "url": &thread_base_url,
            "isPartOf": {
                "@type": "WebPage",
                "name": &thread.category_name,
                "url": &category_canonical_url
            },
            "author": {
                "@type": "Person",
                "name": &opening_post.author_name,
                "url": canonical_page_url(
                    &state,
                    &headers,
                    &state.url(&format!("/u/{}", opening_post.author_name)),
                )
            },
            "datePublished": &opening_post.created_at_raw,
            "dateModified": &date_modified,
            "interactionStatistic": [
                {"@type": "InteractionCounter", "interactionType": "https://schema.org/ReplyAction", "userInteractionCount": thread.reply_count},
                {"@type": "InteractionCounter", "interactionType": "https://schema.org/LikeAction", "userInteractionCount": thread.reaction_count},
                {"@type": "InteractionCounter", "interactionType": "https://schema.org/ViewAction", "userInteractionCount": thread.view_count}
            ]
        });
        let schema_object = schema
            .as_object_mut()
            .expect("DiscussionForumPosting schema is a JSON object");
        if !opening_post_text.trim().is_empty() {
            schema_object.insert("text".into(), serde_json::json!(&opening_post_text));
        }
        if let Some(image_value) = schema_image_value(&opening_post_images) {
            schema_object.insert("image".into(), image_value);
        }
        if !comments.is_empty() {
            schema_object.insert("comment".into(), serde_json::json!(comments));
        }
        if visible_reply_count > 0 {
            schema_object.insert(
                "commentCount".into(),
                serde_json::json!(visible_reply_count),
            );
        }
        json_ld(schema)
    });
    let thread_locked = thread.is_locked;
    let attachment_max_kb = state.db.forum_extended_settings().upload_max_kb;
    let composer_preview_url = state.url(&format!("/threads/{}/preview-body", thread.id));
    let composer_draft_url = state.url(&format!("/threads/{}/draft", thread.id));
    let composer_thread_id = thread.id.to_string();
    let composer_placeholder = chrome.ui.write_reply_placeholder.clone();
    let out_of_bounds_page = q.page.is_some_and(|p| p == 0 || p > pagination.total_pages);
    let robots_content = if sort_by_reactions || out_of_bounds_page {
        "noindex, follow"
    } else {
        "index, follow, max-image-preview:large"
    };
    let response = render_html_with_nonce(true, |csp_nonce| ThreadTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        canonical_url,
        robots_content: robots_content.into(),
        schema_json,
        breadcrumb_schema_json,
        csp_nonce,
        meta_description,
        og_image_url,
        active_tab: "trending".into(),
        thread,
        category_path,
        posts,
        pagination,
        sort_by_reactions,
        move_forums,
        prefix_options,
        share_links,
        is_following,
        stats,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        can_moderate: can_moderate_this_thread,
        can_reply,
        thread_locked,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        attachment_max_kb,
        composer_preview_url,
        composer_draft_url,
        composer_thread_id,
        composer_value: String::new(),
        composer_placeholder,
        render_us: start.elapsed().as_micros(),
    });
    if let Some(token) = visitor_cookie {
        visitor_cookie_response(response, &token, state.cookie_path())
    } else {
        response
    }
}

pub(crate) async fn post_permalink_redirect(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    if !state.db.can_view_post(post_id, actor).unwrap_or(false) {
        let heading = chrome.ui.error_discussion_not_found.clone();
        return not_found_response(&state, chrome, heading, start);
    }
    match state.db.get_post_location(post_id, POSTS_PER_PAGE) {
        Ok(Some((thread_id, slug, page))) => {
            let target = if page > 1 {
                format!(
                    "/threads/{}.{}/?page={}#post-{}",
                    slug, thread_id, page, post_id
                )
            } else {
                format!("/threads/{}.{}/#post-{}", slug, thread_id, post_id)
            };
            Redirect::to(&state.url(&target)).into_response()
        }
        Ok(None) => {
            let heading = chrome.ui.error_discussion_not_found.clone();
            not_found_response(&state, chrome, heading, start)
        }
        Err(err) => db_error_response(&state, err, "post_permalink_redirect"),
    }
}

pub(crate) async fn user_profile_page(
    State(state): State<AppState>,
    Path(username): Path<String>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    let (mut profile, threads, recent_posts) = match state.db.get_user_profile_for(&username, actor)
    {
        Ok(Some(v)) => v,
        Ok(None) => {
            let heading = chrome.ui.error_user_not_found.clone();
            return not_found_response(&state, chrome, heading, start);
        }
        Err(err) => return db_error_response(&state, err, "get_user_profile"),
    };
    let raw_avatar_url = profile.avatar_url.clone();
    if profile.avatar_url.starts_with('/') {
        profile.avatar_url = state.url(&profile.avatar_url);
    }
    let stats = default_stats(&state.db);
    let is_own_profile = chrome.session.user_id == Some(profile.id);
    let can_ban_profile = actor.can_ban_target(profile.is_admin, profile.is_moderator);
    let public_base = seo_public_base_url(&state, &headers);
    let canonical_url = canonical_page_url(
        &state,
        &headers,
        &state.url(&format!("/u/{}", profile.username)),
    );
    let fallback_profile_desc = format!("{} - {}", profile.username, chrome.site_name);
    let meta_description = truncate_description(
        if profile.bio.trim().is_empty() {
            &fallback_profile_desc
        } else {
            profile.bio.trim()
        },
        155,
    );
    let fallback_logo = if chrome.logo_url.is_empty() {
        state.url("/static/img/neoforum-icon.png")
    } else {
        chrome.logo_url.clone()
    };
    let profile_avatar_abs = if raw_avatar_url.trim().is_empty() {
        None
    } else {
        Some(absolute_asset_url(
            &public_base,
            raw_avatar_url.trim(),
            &state.base_path,
        ))
    };
    let og_image_url = profile_avatar_abs
        .clone()
        .unwrap_or_else(|| absolute_asset_url(&public_base, &fallback_logo, &state.base_path));
    let public_post_count = state.db.user_public_post_count(profile.id).unwrap_or(0);
    let is_indexable = !profile.is_banned && public_post_count > 0;
    let robots_content = if is_indexable {
        "index, follow, max-image-preview:large"
    } else {
        "noindex, follow"
    };
    let (profile_schema_json, breadcrumb_schema_json) = if is_indexable {
        let mut person = serde_json::json!({
            "@type": "Person",
            "@id": format!("{canonical_url}#person"),
            "name": &profile.username,
            "alternateName": &profile.username,
            "identifier": profile.id.to_string(),
            "url": &canonical_url,
            "interactionStatistic": {
                "@type": "InteractionCounter",
                "interactionType": "https://schema.org/WriteAction",
                "userInteractionCount": public_post_count
            }
        });
        if let Some(person_obj) = person.as_object_mut() {
            let bio = profile.bio.trim();
            if !bio.is_empty() {
                person_obj.insert("description".into(), serde_json::json!(bio));
            }
            if let Some(avatar) = profile_avatar_abs.as_deref() {
                person_obj.insert("image".into(), serde_json::json!(avatar));
            }
            let website = profile.website.trim();
            if website.starts_with("https://") || website.starts_with("http://") {
                person_obj.insert("sameAs".into(), serde_json::json!([website]));
            }
        }
        let mut schema = serde_json::json!({
            "@context": "https://schema.org",
            "@type": "ProfilePage",
            "@id": &canonical_url,
            "url": &canonical_url,
            "mainEntity": person
        });
        if !profile.joined_at_raw.trim().is_empty() {
            schema["dateCreated"] = serde_json::json!(&profile.joined_at_raw);
        }
        let breadcrumbs = breadcrumb_schema(vec![
            (
                chrome.ui.nav_forums.clone(),
                canonical_page_url(&state, &headers, &state.url("/")),
            ),
            (profile.username.clone(), canonical_url.clone()),
        ]);
        (json_ld(schema), breadcrumbs)
    } else {
        (String::new(), String::new())
    };
    render_html_with_nonce(is_indexable, |csp_nonce| ProfileTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        canonical_url,
        robots_content: robots_content.into(),
        meta_description,
        og_image_url,
        profile_schema_json,
        breadcrumb_schema_json,
        csp_nonce,
        active_tab: "profile".into(),
        profile,
        threads,
        recent_posts,
        is_own_profile,
        can_ban_profile,
        stats,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn bookmarks_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let Some(user_id) = chrome.session.user_id else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let actor = chrome.session.actor();
    let bookmarks = match state.db.list_user_bookmarks_for(user_id, actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "list_user_bookmarks"),
    };
    let stats = default_stats(&state.db);
    render_html(BookmarksTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        active_tab: "bookmarks".into(),
        bookmarks,
        stats,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn format_sitemap_lastmod(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(
            dt.with_timezone(&Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        );
    }
    trimmed
        .get(..10)
        .filter(|date| date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-')
        .map(str::to_string)
}

fn format_rss_pub_date(raw: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|dt| dt.with_timezone(&Utc).to_rfc2822())
}

pub(crate) async fn sitemap_xml(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let entries = match state.db.list_public_sitemap_entries() {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "sitemap_entries"),
    };
    let base = seo_public_base_url(&state, &headers);
    let root = base.trim_end_matches('/');

    let mut xml = String::with_capacity(4096);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    xml.push_str(&format!("  <url><loc>{}/</loc></url>\n", xml_escape(root)));
    xml.push_str(&format!(
        "  <url><loc>{}/forums</loc></url>\n",
        xml_escape(root)
    ));
    for cat in entries.categories {
        xml.push_str(&format!(
            "  <url><loc>{}/forums/{}.{}/</loc></url>\n",
            xml_escape(root),
            xml_escape(&cat.slug),
            cat.id
        ));
    }
    for thread in entries.threads {
        if let Some(lastmod) = format_sitemap_lastmod(&thread.last_post_at) {
            xml.push_str(&format!(
                "  <url><loc>{}/threads/{}.{}/</loc><lastmod>{}</lastmod></url>\n",
                xml_escape(root),
                xml_escape(&thread.slug),
                thread.id,
                xml_escape(&lastmod)
            ));
        } else {
            xml.push_str(&format!(
                "  <url><loc>{}/threads/{}.{}/</loc></url>\n",
                xml_escape(root),
                xml_escape(&thread.slug),
                thread.id
            ));
        }
    }
    xml.push_str("</urlset>\n");

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response()
}

pub(crate) async fn robots_txt(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let base = seo_public_base_url(&state, &headers);
    let root = base.trim_end_matches('/');
    let prefix = state.base_path.trim_end_matches('/');

    let body = format!(
        "User-agent: *\n\
         Allow: {prefix}/\n\
         Disallow: {prefix}/admin\n\
         Disallow: {prefix}/account\n\
         Disallow: {prefix}/install\n\
         Disallow: {prefix}/search\n\
         Disallow: {prefix}/new\n\
         Disallow: {prefix}/bookmarks\n\
         Disallow: {prefix}/followed\n\
         Disallow: {prefix}/notifications\n\
         Disallow: {prefix}/email/\n\
         \n\
         Sitemap: {root}/sitemap.xml\n"
    );

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

fn render_rss_response(
    title: &str,
    channel_link: &str,
    feed_url: &str,
    description: &str,
    locale: &str,
    root: &str,
    items: Vec<crate::db::RssThreadEntry>,
) -> Response {
    let last_build_date = items
        .first()
        .and_then(|item| format_rss_pub_date(&item.created_at))
        .unwrap_or_else(|| Utc::now().to_rfc2822());

    let mut xml = String::with_capacity(4096);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    xml.push_str("  <channel>\n");
    xml.push_str(&format!("    <title>{}</title>\n", xml_escape(title)));
    xml.push_str(&format!("    <link>{}</link>\n", xml_escape(channel_link)));
    xml.push_str(&format!(
        "    <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\" />\n",
        xml_escape(feed_url)
    ));
    xml.push_str(&format!(
        "    <description>{}</description>\n",
        xml_escape(description)
    ));
    xml.push_str(&format!(
        "    <language>{}</language>\n",
        xml_escape(locale)
    ));
    xml.push_str(&format!(
        "    <lastBuildDate>{}</lastBuildDate>\n",
        xml_escape(&last_build_date)
    ));
    for item in items {
        let item_url = format!("{root}/threads/{}.{}/", item.slug, item.id);
        xml.push_str("    <item>\n");
        xml.push_str(&format!(
            "      <title>{}</title>\n",
            xml_escape(&item.title)
        ));
        xml.push_str(&format!("      <link>{}</link>\n", xml_escape(&item_url)));
        xml.push_str(&format!(
            "      <guid isPermaLink=\"true\">{}</guid>\n",
            xml_escape(&item_url)
        ));
        xml.push_str(&format!(
            "      <category>{}</category>\n",
            xml_escape(&item.category_name)
        ));
        xml.push_str(&format!(
            "      <dc:creator>{}</dc:creator>\n",
            xml_escape(&item.author_name)
        ));
        if let Some(pub_date) = format_rss_pub_date(&item.created_at) {
            xml.push_str(&format!(
                "      <pubDate>{}</pubDate>\n",
                xml_escape(&pub_date)
            ));
        }
        if !item.summary.is_empty() {
            xml.push_str(&format!(
                "      <description>{}</description>\n",
                xml_escape(&item.summary)
            ));
        }
        xml.push_str("    </item>\n");
    }
    xml.push_str("  </channel>\n");
    xml.push_str("</rss>\n");

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")],
        xml,
    )
        .into_response()
}

pub(crate) async fn rss_xml(State(state): State<AppState>, headers: HeaderMap) -> Response {
    const RSS_ITEM_LIMIT: usize = 30;
    let items = match state.db.list_public_rss_threads(RSS_ITEM_LIMIT) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "rss_threads"),
    };
    let stats = default_stats(&state.db);
    let (site_name, _) = branded(&state);
    let ui = ui_text(&state);
    let base = seo_public_base_url(&state, &headers);
    let root = base.trim_end_matches('/');
    let channel_link = format!("{root}/");
    let feed_url = format!("{root}/rss.xml");
    let description = if stats.site_tagline.trim().is_empty() {
        site_name.as_str()
    } else {
        stats.site_tagline.trim()
    };
    render_rss_response(
        &site_name,
        &channel_link,
        &feed_url,
        description,
        &ui.locale,
        root,
        items,
    )
}

pub(crate) async fn category_rss_xml(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    const RSS_ITEM_LIMIT: usize = 30;
    let cat_id = parse_dot_id(&slug_id);
    if cat_id <= 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let public_nodes = match state
        .db
        .list_categories_for(crate::permissions::Actor::default())
    {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "category_rss_nodes"),
    };
    let Some(cat) = public_nodes
        .iter()
        .find(|c| c.id == cat_id && (c.is_forum() || c.is_category()))
        .cloned()
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let expected_segment = format!("{}.{}", cat.slug, cat.id);
    if slug_id != expected_segment {
        return Redirect::permanent(&state.url(&format!("/forums/{expected_segment}/rss.xml")))
            .into_response();
    }
    let mut target_ids = HashSet::new();
    if cat.is_forum() {
        target_ids.insert(cat.id);
    } else {
        for node in &public_nodes {
            if !node.is_forum() {
                continue;
            }
            let mut cursor = node.parent_id;
            while let Some(pid) = cursor {
                if pid == cat.id {
                    target_ids.insert(node.id);
                    break;
                }
                cursor = public_nodes
                    .iter()
                    .find(|parent| parent.id == pid)
                    .and_then(|parent| parent.parent_id);
            }
        }
    }
    let items = match state
        .db
        .list_public_rss_threads_in_categories(Some(&target_ids), RSS_ITEM_LIMIT)
    {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "category_rss_threads"),
    };
    let stats = default_stats(&state.db);
    let (site_name, _) = branded(&state);
    let ui = ui_text(&state);
    let base = seo_public_base_url(&state, &headers);
    let root = base.trim_end_matches('/');
    let channel_title = format!("{} | {}", cat.name, site_name);
    let channel_link = format!("{root}/forums/{expected_segment}/");
    let feed_url = format!("{root}/forums/{expected_segment}/rss.xml");
    let description = if !cat.description.trim().is_empty() {
        cat.description.trim()
    } else if !stats.site_tagline.trim().is_empty() {
        stats.site_tagline.trim()
    } else {
        channel_title.as_str()
    };
    render_rss_response(
        &channel_title,
        &channel_link,
        &feed_url,
        description,
        &ui.locale,
        root,
        items,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_trailing_dot_ids() {
        assert_eq!(parse_dot_id("hello-world.42"), 42);
        assert_eq!(parse_dot_id("v2.4.3-release.108"), 108);
        assert_eq!(parse_dot_id("99"), 99);
        assert_eq!(parse_dot_id("not-an-id"), 0);
    }

    #[test]
    fn builds_canonical_thread_redirects() {
        assert_eq!(
            thread_redirect_url("rust-forum", 7, None, None),
            "/threads/rust-forum.7/"
        );
        assert_eq!(
            thread_redirect_url("rust-forum", 7, Some("reaction_score"), None),
            "/threads/rust-forum.7/?view=reaction_score"
        );
        assert_eq!(
            thread_redirect_url("rust-forum", 7, None, Some(2)),
            "/threads/rust-forum.7/?page=2"
        );
        assert_eq!(
            thread_redirect_url("rust-forum", 7, Some("reaction_score"), Some(3)),
            "/threads/rust-forum.7/?view=reaction_score&page=3"
        );
        assert_eq!(
            thread_redirect_url("rust-forum", 7, None, Some(1)),
            "/threads/rust-forum.7/"
        );
    }

    #[test]
    fn truncates_meta_descriptions_at_word_boundaries() {
        let description = truncate_description(
            "A concise forum description that should end near the requested limit without cutting a word in half.",
            40,
        );
        assert_eq!(description, "A concise forum description that...");
        assert!(description.chars().count() <= 40);
    }

    #[test]
    fn extracts_unique_image_sources_and_formats_schema_value() {
        let html = "<p><img src=\"/i/one\" alt=\"a\"><img src=\"/i/one\" alt=\"dup\"><img src=\"/i/two?a=1&amp;b=2\" alt=\"b\"></p>";
        let images = all_image_sources(html);
        assert_eq!(images, vec!["/i/one", "/i/two?a=1&b=2"]);
        assert_eq!(schema_image_value(&[]), None);
        assert_eq!(
            schema_image_value(&["https://example.test/i/one".to_string()]),
            Some(serde_json::json!("https://example.test/i/one"))
        );
        assert_eq!(
            schema_image_value(&[
                "https://example.test/i/one".to_string(),
                "https://example.test/i/two".to_string(),
            ]),
            Some(serde_json::json!([
                "https://example.test/i/one",
                "https://example.test/i/two"
            ]))
        );
    }

    #[test]
    fn formats_sitemap_lastmod_as_utc_iso8601() {
        assert_eq!(
            format_sitemap_lastmod("2026-12-12T11:19:24+03:00"),
            Some("2026-12-12T08:19:24Z".to_string())
        );
        assert_eq!(
            format_sitemap_lastmod("2026-12-12 08:19:24"),
            Some("2026-12-12".to_string())
        );
        assert_eq!(format_sitemap_lastmod("invalid"), None);
    }
}
