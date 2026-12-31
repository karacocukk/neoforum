use crate::{
    models::{Category, NewReplyForm, NewThreadForm, ReactForm},
    permissions::Actor,
    security::{client_ip, rate_limited_response},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    time::{Duration, Instant},
};

const POST_RATE_LIMIT: usize = 12;
const POST_RATE_WINDOW: Duration = Duration::from_secs(300);
const REACT_RATE_LIMIT: usize = 45;
const REACT_RATE_WINDOW: Duration = Duration::from_secs(60);
const ATTACHMENT_RATE_LIMIT: usize = 20;
const SEARCH_RATE_LIMIT: usize = 60;
const SEARCH_RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_TITLE_CHARS: usize = 160;
const MAX_PREFIX_CHARS: usize = 32;
const MAX_THREAD_BODY_CHARS: usize = 32_000;
const MAX_REPLY_BODY_CHARS: usize = 16_000;
const MAX_SEARCH_CHARS: usize = 120;
const MAX_THREAD_TAGS: usize = 3;

fn parse_thread_tags(form: &NewThreadForm) -> std::result::Result<Vec<String>, ()> {
    let raw_tags = form.tags.as_deref().unwrap_or("").trim();
    let requested: Vec<String> = if raw_tags.is_empty() {
        form.prefix
            .as_deref()
            .map(str::trim)
            .filter(|prefix| !prefix.is_empty())
            .map(|prefix| vec![prefix.to_string()])
            .unwrap_or_default()
    } else {
        serde_json::from_str::<Vec<String>>(raw_tags).map_err(|_| ())?
    };
    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for raw in requested {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > MAX_PREFIX_CHARS {
            return Err(());
        }
        if seen.insert(tag.to_ascii_lowercase()) {
            tags.push(tag.to_string());
        }
    }
    if tags.len() > MAX_THREAD_TAGS {
        return Err(());
    }
    Ok(tags)
}

fn build_forum_picker_nodes(all: &[Category], actor: Actor) -> Vec<ForumPickerNode> {
    let selectable: HashSet<i64> = all
        .iter()
        .filter(|category| category.is_forum() && actor.can_write_access(&category.post_access))
        .map(|category| category.id)
        .collect();
    let parents: HashMap<i64, Option<i64>> = all
        .iter()
        .map(|category| (category.id, category.parent_id))
        .collect();
    let mut keep = HashSet::new();
    for id in &selectable {
        let mut current = Some(*id);
        while let Some(category_id) = current {
            if !keep.insert(category_id) {
                break;
            }
            current = parents.get(&category_id).copied().flatten();
        }
    }
    let mut child_counts: HashMap<i64, usize> = HashMap::new();
    for category in all {
        if !keep.contains(&category.id) {
            continue;
        }
        if let Some(parent_id) = category.parent_id {
            if keep.contains(&parent_id) {
                *child_counts.entry(parent_id).or_default() += 1;
            }
        }
    }
    all.iter()
        .filter(|category| keep.contains(&category.id) && !category.is_link())
        .map(|category| ForumPickerNode {
            id: category.id,
            parent_id: category.parent_id.unwrap_or(0),
            name: category.name.clone(),
            depth: category.depth,
            is_category: category.is_category(),
            is_selectable: selectable.contains(&category.id),
            has_children: child_counts.contains_key(&category.id),
        })
        .collect()
}

pub(crate) async fn new_thread_form(
    State(state): State<AppState>,
    Query(q): Query<NewThreadQuery>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    if chrome.session.user_id.is_none() {
        return Redirect::to(&state.url("/login")).into_response();
    }
    let actor = chrome.session.actor();
    let all_categories = match state.db.list_categories_for(actor) {
        Ok(v) => v,
        Err(err) => return db_error_response(&state, err, "new_thread_categories"),
    };
    let categories: Vec<Category> = all_categories
        .iter()
        .filter(|category| category.is_forum() && actor.can_write_access(&category.post_access))
        .cloned()
        .collect();
    let forum_picker_nodes = build_forum_picker_nodes(&all_categories, actor);
    let visible_category_ids: Vec<i64> =
        all_categories.iter().map(|category| category.id).collect();
    let prefix_suggestions = state
        .db
        .list_thread_prefixes(&visible_category_ids, 200)
        .unwrap_or_default();
    let stats = default_stats(&state.db);
    let attachment_max_kb = state.db.forum_extended_settings().upload_max_kb;
    let composer_preview_url = state.url("/preview-body");
    let composer_placeholder = chrome.ui.thread_body_placeholder.clone();
    let selected = q
        .cat
        .filter(|id| categories.iter().any(|category| category.id == *id))
        .or_else(|| categories.first().map(|c| c.id))
        .unwrap_or(1);
    render_html(NewThreadTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        active_tab: "new".into(),
        categories,
        forum_picker_nodes,
        prefix_suggestions,
        stats,
        selected_category_id: selected,
        attachment_max_kb,
        composer_preview_url,
        composer_draft_url: String::new(),
        composer_thread_id: String::new(),
        composer_value: String::new(),
        composer_placeholder,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn create_thread_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<NewThreadForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let user_id = ctx.user_id;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if let Some(remaining_secs) = state.db.new_account_cooldown_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_new_account_cooldown,
        );
    }
    if let Some(remaining_secs) = state.db.posting_mute_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_posting_muted,
        );
    }
    let actor = ctx.actor();
    let mail_cfg = state.db.mail_settings();
    if mail_cfg.is_enabled()
        && mail_cfg.require_email_verification
        && !actor.can_moderate()
        && !state.db.is_user_email_verified(user_id).unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_email_verification_required,
        )
            .into_response();
    }
    match state.db.can_post_in_category_for(form.category_id, actor) {
        Ok(true) => {}
        Ok(false) => {
            return (
                StatusCode::FORBIDDEN,
                ui_text(&state).error_forum_posting_disabled,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "can_post_in_category"),
    }
    let title = form.title.trim();
    let body = form.body.trim();
    if title.chars().count() < 4 || body.chars().count() < 4 {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_title_body_short,
        )
            .into_response();
    }
    let tags = match parse_thread_tags(&form) {
        Ok(tags) => tags,
        Err(()) => {
            return (
                StatusCode::BAD_REQUEST,
                ui_text(&state).error_content_too_long,
            )
                .into_response();
        }
    };
    if title.chars().count() > MAX_TITLE_CHARS || body.chars().count() > MAX_THREAD_BODY_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    let is_wiki = form.is_wiki.as_deref() == Some("on");
    let origin = crate::web::forum::seo_public_origin_url(&state, &headers);
    let hold_pending =
        state
            .db
            .should_hold_for_link_approval(user_id, actor.can_moderate(), body, Some(&origin));
    match state.db.create_thread_with_tags_pending(
        form.category_id,
        user_id,
        title,
        &tags,
        body,
        is_wiki,
        hold_pending,
    ) {
        Ok((id, slug)) => {
            if hold_pending {
                Redirect::to(&state.url("/account?notice=pending_approval")).into_response()
            } else {
                Redirect::to(&state.url(&format!("/threads/{}.{}/", slug, id))).into_response()
            }
        }
        Err(err) => db_error_response(&state, err, "create_thread"),
    }
}

pub(crate) async fn add_reply_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<NewReplyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_reply,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_reply,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let actor = ctx.actor();
    let can_moderate = actor.can_moderate();
    let csrf_token = ctx.csrf_token;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.can_reply_in_thread_for(thread_id, actor) {
        Ok(Some((false, _))) | Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Ok(Some((true, false))) => {
            return (
                StatusCode::FORBIDDEN,
                ui_text(&state).error_forum_reply_disabled,
            )
                .into_response();
        }
        Ok(Some((true, true))) => {}
        Err(err) => return db_error_response(&state, err, "can_reply_in_thread_for"),
    }
    let mail_cfg = state.db.mail_settings();
    if mail_cfg.is_enabled()
        && mail_cfg.require_email_verification
        && !can_moderate
        && !state.db.is_user_email_verified(user_id).unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_email_verification_required,
        )
            .into_response();
    }
    match state.db.is_thread_locked(thread_id) {
        Ok(Some(true)) => {
            return (StatusCode::FORBIDDEN, ui_text(&state).error_thread_locked).into_response();
        }
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Ok(Some(false)) => {}
        Err(err) => return db_error_response(&state, err, "check_thread_locked"),
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if let Some(remaining_secs) = state.db.new_account_cooldown_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_new_account_cooldown,
        );
    }
    if let Some(remaining_secs) = state.db.posting_mute_remaining_secs(user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_posting_muted,
        );
    }
    if !can_moderate && state.db.is_thread_pending(thread_id).ok().flatten() == Some(true) {
        return (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response();
    }
    let body = form.body.trim();
    if body.chars().count() < 2 {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_reply_empty).into_response();
    }
    if body.chars().count() > MAX_REPLY_BODY_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    let origin = crate::web::forum::seo_public_origin_url(&state, &headers);
    let hold_pending =
        state
            .db
            .should_hold_for_link_approval(user_id, can_moderate, body, Some(&origin));
    match state
        .db
        .add_reply_with_approval(thread_id, user_id, body, hold_pending)
    {
        Ok(mut post) => {
            let _ = state.db.delete_reply_draft(user_id, thread_id);
            if hold_pending {
                let ui = ui_text(&state);
                let msg = ammonia::clean_text(&ui.notice_pending_approval);
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    format!("<div class=\"post-card\" role=\"status\"><div class=\"post-body\"><p>{msg}</p></div></div>"),
                )
                    .into_response();
            }
            if mail_cfg.is_enabled() && mail_cfg.send_followed_reply_emails {
                if let Ok(targets) = state.db.collect_followed_reply_email_targets(
                    thread_id,
                    user_id,
                    mail_cfg.require_email_verification,
                ) {
                    if !targets.is_empty() {
                        if let Ok(tpl) = state.db.get_email_template("followed_reply") {
                            let (forum_name, _) = branded(&state);
                            let base_url = crate::mail::resolve_public_base_url(
                                &mail_cfg.site_base_url,
                                &headers,
                                &state.base_path,
                            );
                            let reply_author = ctx.username.clone();
                            let reply_snippet = crate::markdown::plain_snippet(body, 220);
                            let post_id = post.id;
                            let db_bg = state.db.clone();
                            let mail_cfg_bg = mail_cfg.clone();
                            tokio::spawn(async move {
                                for target in targets {
                                    let action_url = format!("{base_url}/posts/{post_id}");
                                    let unsub_url = format!(
                                        "{base_url}/email/unsubscribe?token={}",
                                        target.unsub_token
                                    );
                                    let thread_unsub_url = format!(
                                        "{base_url}/email/unsubscribe?token={}&thread={thread_id}",
                                        target.unsub_token
                                    );
                                    let rendered = crate::mail::render_followed_reply_template(
                                        &tpl,
                                        &crate::mail::TemplateVars {
                                            forum_name: &forum_name,
                                            site_url: &base_url,
                                            username: &target.username,
                                            email: &target.email,
                                            action_url: &action_url,
                                            expires_minutes: 0,
                                        },
                                        &crate::mail::FollowedReplyVars {
                                            thread_title: &target.thread_title,
                                            reply_author: &reply_author,
                                            reply_snippet: &reply_snippet,
                                            unsubscribe_url: &unsub_url,
                                            thread_unfollow_url: &thread_unsub_url,
                                        },
                                    );
                                    match crate::mail::send_email(
                                        &mail_cfg_bg,
                                        &target.email,
                                        &rendered,
                                    )
                                    .await
                                    {
                                        Ok(()) => db_bg.record_mail_log(
                                            "followed_reply",
                                            &target.email,
                                            &mail_cfg_bg.provider,
                                            "sent",
                                            "",
                                        ),
                                        Err(err) => db_bg.record_mail_log(
                                            "followed_reply",
                                            &target.email,
                                            &mail_cfg_bg.provider,
                                            "failed",
                                            &err,
                                        ),
                                    }
                                }
                            });
                        }
                    }
                }
            }
            let origin = crate::web::forum::seo_public_origin_url(&state, &headers);
            post.body_html = crate::markdown::enhance_post_images_for_display(
                &crate::markdown::adjust_link_rel_for_origin(&post.body_html, &origin),
                &state.base_path,
                &origin,
                &state.uploads_dir,
                false,
            );
            post.can_mark_solution =
                !post.is_first_post && !post.is_hidden && (can_moderate || post.is_op);
            render_html(PostPartial {
                ui: ui_text(&state),
                base_path: state.base_path.clone(),
                post,
                can_moderate,
                can_reply: true,
                thread_locked: false,
                account_name: ctx.username,
                csrf_token,
            })
        }
        Err(err) => db_error_response(&state, err, "add_reply"),
    }
}

pub(crate) async fn get_reply_draft(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !state
        .db
        .can_view_thread(thread_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.get_reply_draft(ctx.user_id, thread_id) {
        Ok(Some(body)) => axum::Json(serde_json::json!({"body":body})).into_response(),
        Ok(None) => axum::Json(serde_json::json!({"body":""})).into_response(),
        Err(err) => db_error_response(&state, err, "get_reply_draft"),
    }
}

pub(crate) async fn save_reply_draft(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ReplyDraftForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_reply_in_thread_for(thread_id, ctx.actor())
        .unwrap_or(Some((false, false)))
        .is_some_and(|(view, reply)| view && reply)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.is_thread_locked(thread_id) {
        Ok(Some(true)) => {
            return (StatusCode::FORBIDDEN, ui_text(&state).error_thread_locked).into_response();
        }
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Ok(Some(false)) => {}
        Err(err) => return db_error_response(&state, err, "draft_thread_lock"),
    }
    let body: String = form.body.chars().take(MAX_REPLY_BODY_CHARS).collect();
    let result = if body.trim().is_empty() {
        state.db.delete_reply_draft(ctx.user_id, thread_id)
    } else {
        state.db.save_reply_draft(ctx.user_id, thread_id, &body)
    };
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => db_error_response(&state, err, "save_reply_draft"),
    }
}

pub(crate) async fn upload_attachment(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<AttachmentUploadForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (StatusCode::UNAUTHORIZED, "Sign in to upload images").into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) = state.rate_limiter.check(
        &ip,
        "attachment_upload",
        ATTACHMENT_RATE_LIMIT,
        POST_RATE_WINDOW,
    ) {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if form.thread_id.is_some() == form.category_id.is_some() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let actor = ctx.actor();
    if let Some(thread_id) = form.thread_id {
        match state.db.can_reply_in_thread_for(thread_id, actor) {
            Ok(Some((false, _))) | Ok(None) => {
                return (
                    StatusCode::NOT_FOUND,
                    ui_text(&state).error_discussion_not_found,
                )
                    .into_response();
            }
            Ok(Some((true, false))) => {
                return (
                    StatusCode::FORBIDDEN,
                    ui_text(&state).error_forum_reply_disabled,
                )
                    .into_response();
            }
            Ok(Some((true, true))) => {}
            Err(err) => return db_error_response(&state, err, "attachment_reply_permission"),
        }
        match state.db.is_thread_locked(thread_id) {
            Ok(Some(true)) => {
                return (StatusCode::FORBIDDEN, ui_text(&state).error_thread_locked)
                    .into_response();
            }
            Ok(None) => {
                return (
                    StatusCode::NOT_FOUND,
                    ui_text(&state).error_discussion_not_found,
                )
                    .into_response();
            }
            Ok(Some(false)) => {}
            Err(err) => return db_error_response(&state, err, "attachment_thread_lock"),
        }
    } else {
        match state
            .db
            .can_post_in_category_for(form.category_id.unwrap_or_default(), actor)
        {
            Ok(true) => {}
            Ok(false) => {
                return (
                    StatusCode::FORBIDDEN,
                    ui_text(&state).error_forum_posting_disabled,
                )
                    .into_response();
            }
            Err(err) => return db_error_response(&state, err, "attachment_category_permission"),
        }
    }
    if let Some(remaining_secs) = state.db.new_account_cooldown_remaining_secs(ctx.user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_new_account_cooldown,
        );
    }
    if let Some(remaining_secs) = state.db.posting_mute_remaining_secs(ctx.user_id) {
        return rate_limited_response(
            remaining_secs.max(1) as u64,
            ui_text(&state).error_posting_muted,
        );
    }
    let mail_cfg = state.db.mail_settings();
    if mail_cfg.is_enabled()
        && mail_cfg.require_email_verification
        && !actor.can_moderate()
        && !state
            .db
            .is_user_email_verified(ctx.user_id)
            .unwrap_or(false)
    {
        return (
            StatusCode::FORBIDDEN,
            ui_text(&state).error_email_verification_required,
        )
            .into_response();
    }
    let settings = state.db.forum_extended_settings();
    let max_bytes = settings.upload_max_kb.max(1) as usize * 1024;
    // Base64 inflates payloads ~4/3; keep the request cap in line with the
    // configured decoded limit instead of a fixed 5 MB.
    let data_url_cap = max_bytes / 3 * 4 + 8192;
    if form.data_url.len() > data_url_cap {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let options = crate::security::AttachmentSaveOptions {
        max_bytes,
        convert_webp: settings.upload_webp_enabled,
        max_dimension: settings.upload_max_dimension.max(0) as u32,
    };
    let uploads_dir = state.uploads_dir.clone();
    let data_url = form.data_url;
    let save_result = tokio::task::spawn_blocking(move || {
        crate::security::save_post_attachment(&uploads_dir, &data_url, &options)
    })
    .await;
    match save_result {
        Ok(Ok(saved)) => axum::Json(serde_json::json!({
            "url": state.url(&saved.short_url),
            "file_url": state.url(&saved.file_url),
            "user_id": ctx.user_id
        }))
        .into_response(),
        Ok(Err("image resolution too large")) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            ui_text(&state).attachment_resolution_too_large,
        )
            .into_response(),
        Ok(Err("image exceeds max size")) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            ui_text(&state).attachment_too_large,
        )
            .into_response(),
        Ok(Err(_)) => (StatusCode::BAD_REQUEST, "Unsupported or invalid image").into_response(),
        Err(err) => {
            tracing::error!(?err, "attachment save task failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_internal,
            )
                .into_response()
        }
    }
}

pub(crate) async fn short_attachment(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let Some((name, mime)) = crate::security::resolve_short_attachment(&state.uploads_dir, &id)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(state.uploads_dir.join(name)).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(crate) async fn toggle_follow_thread(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_view_thread(thread_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Err(err) = state.db.toggle_thread_follow(ctx.user_id, thread_id) {
        return db_error_response(&state, err, "toggle_thread_follow");
    }
    match state.db.get_thread_canonical(thread_id) {
        Ok(Some((id, slug))) => {
            Redirect::to(&state.url(&format!("/threads/{slug}.{id}/"))).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "thread_canonical_after_follow"),
    }
}

pub(crate) async fn mark_thread_read_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_view_thread(thread_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.mark_thread_read(ctx.user_id, thread_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => db_error_response(&state, err, "mark_thread_read"),
    }
}

pub(crate) async fn move_thread_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MoveThreadForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_view_category(form.category_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !can_moderate_category(&state, &ctx, form.category_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state
        .db
        .move_thread(thread_id, form.category_id, ctx.user_id)
    {
        Ok(true) => match state.db.get_thread_canonical(thread_id) {
            Ok(Some((id, slug))) => {
                Redirect::to(&state.url(&format!("/threads/{slug}.{id}/"))).into_response()
            }
            Ok(None) => StatusCode::NOT_FOUND.into_response(),
            Err(err) => db_error_response(&state, err, "thread_canonical_after_move"),
        },
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "move_thread"),
    }
}

pub(crate) async fn set_post_hidden_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    set_post_visibility(state, post_id, headers, form, true).await
}

pub(crate) async fn restore_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    set_post_visibility(state, post_id, headers, form, false).await
}

async fn set_post_visibility(
    state: AppState,
    post_id: i64,
    headers: HeaderMap,
    form: CsrfOnlyForm,
    hidden: bool,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !can_moderate_post(&state, &ctx, post_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.set_post_hidden(post_id, ctx.user_id, hidden) {
        Ok(true) => Redirect::to(&state.url(&format!("/posts/{post_id}"))).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "set_post_hidden"),
    }
}

pub(crate) async fn react_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ReactForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !state
        .db
        .can_interact_with_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "react", REACT_RATE_LIMIT, REACT_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    match state.db.react_to_post(post_id, ctx.user_id, &form.kind) {
        Ok(reactions) => {
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let reaction_summary =
                crate::i18n::format_reaction_count(total_reactions, &ui_text(&state).locale);
            render_html(ReactionsPartial {
                base_path: state.base_path.clone(),
                post_id,
                total_reactions,
                reaction_summary,
                reactions,
            })
        }
        Err(err) => db_error_response(&state, err, "react_to_post"),
    }
}

pub(crate) async fn preview_htmx(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let actor = load_page_chrome(&state, &headers).session.actor();
    if !state.db.can_view_thread(thread_id, actor).unwrap_or(false) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.get_thread_preview(thread_id) {
        Ok(Some(preview)) => render_html(PreviewPartial {
            ui: ui_text(&state),
            preview,
        }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "get_thread_preview"),
    }
}

fn render_preview_html_fragment(body: &str, max_chars: usize) -> Response {
    let body: String = body.chars().take(max_chars).collect();
    let mut res =
        axum::response::Html(crate::markdown::render_safe_markdown(&body)).into_response();
    res.headers_mut().insert(
        axum::http::HeaderName::from_static("x-robots-tag"),
        axum::http::HeaderValue::from_static("noindex, nofollow"),
    );
    res
}

pub(crate) async fn preview_body_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<PreviewBodyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "preview", SEARCH_RATE_LIMIT, SEARCH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !state
        .db
        .can_view_thread(thread_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    render_preview_html_fragment(
        form.body.as_deref().unwrap_or_default(),
        MAX_REPLY_BODY_CHARS,
    )
}

pub(crate) async fn preview_body_generic(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<PreviewBodyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if state.db.session_context(&token).ok().flatten().is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "preview", SEARCH_RATE_LIMIT, SEARCH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    render_preview_html_fragment(
        form.body.as_deref().unwrap_or_default(),
        MAX_THREAD_BODY_CHARS,
    )
}

pub(crate) async fn search_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "search", SEARCH_RATE_LIMIT, SEARCH_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let actor = load_page_chrome(&state, &headers).session.actor();
    let query: String =
        q.q.unwrap_or_default()
            .trim()
            .chars()
            .take(MAX_SEARCH_CHARS)
            .collect();
    let hits = if query.chars().count() >= 2 {
        match state.db.search_fts_for(&query, actor) {
            Ok(v) => v,
            Err(err) => return db_error_response(&state, err, "search_fts"),
        }
    } else {
        Vec::new()
    };
    render_html(SearchPartial {
        ui: ui_text(&state),
        base_path: state.base_path.clone(),
        query,
        hits,
    })
}

pub(crate) fn can_moderate_category(
    state: &AppState,
    ctx: &crate::db::SessionContext,
    category_id: i64,
) -> bool {
    ctx.is_admin
        || ctx.is_moderator
        || state
            .db
            .user_moderates_category(ctx.user_id, category_id)
            .unwrap_or(false)
}

pub(crate) fn can_moderate_thread(
    state: &AppState,
    ctx: &crate::db::SessionContext,
    thread_id: i64,
) -> bool {
    ctx.is_admin
        || ctx.is_moderator
        || state
            .db
            .user_moderates_thread(ctx.user_id, thread_id)
            .unwrap_or(false)
}

pub(crate) fn can_moderate_post(
    state: &AppState,
    ctx: &crate::db::SessionContext,
    post_id: i64,
) -> bool {
    ctx.is_admin
        || ctx.is_moderator
        || state
            .db
            .user_moderates_post(ctx.user_id, post_id)
            .unwrap_or(false)
}

pub(crate) fn require_moderator_csrf(
    state: &AppState,
    headers: &HeaderMap,
    submitted_csrf: &str,
) -> Result<crate::db::SessionContext, Box<Response>> {
    let Some(token) = session_token(headers) else {
        return Err(Box::new(Redirect::to(&state.url("/login")).into_response()));
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Err(Box::new(Redirect::to(&state.url("/login")).into_response()));
    };
    if !ctx.actor().can_moderate_some_forum() {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    if !state
        .db
        .validate_csrf(&token, submitted_csrf)
        .unwrap_or(false)
    {
        return Err(Box::new(
            (StatusCode::FORBIDDEN, ui_text(state).error_csrf_invalid).into_response(),
        ));
    }
    Ok(ctx)
}

pub(crate) async fn toggle_pin_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.toggle_thread_pin(thread_id, ctx.user_id) {
        Ok(Some((slug, _))) => {
            Redirect::to(&state.url(&format!("/threads/{}.{}/", slug, thread_id))).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "toggle_thread_pin"),
    }
}

pub(crate) async fn toggle_lock_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.toggle_thread_lock(thread_id, ctx.user_id) {
        Ok(Some((slug, _))) => {
            Redirect::to(&state.url(&format!("/threads/{}.{}/", slug, thread_id))).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "toggle_thread_lock"),
    }
}

pub(crate) async fn set_thread_prefix_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<SetThreadPrefixForm>,
) -> Response {
    let ctx = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let requested = form.prefix.unwrap_or_default();
    let requested = requested.trim();
    if requested.chars().count() > MAX_PREFIX_CHARS || requested.chars().any(|c| c.is_control()) {
        return (StatusCode::BAD_REQUEST, ui_text(&state).mod_prefix_invalid).into_response();
    }
    let (prefix, prefix_color) = if requested.is_empty() {
        (None, "#1d5fa7".to_string())
    } else {
        let names = state.db.list_tag_names().unwrap_or_default();
        let Some(name) = names
            .iter()
            .find(|name| name.eq_ignore_ascii_case(requested))
            .cloned()
        else {
            return (StatusCode::BAD_REQUEST, ui_text(&state).mod_prefix_invalid).into_response();
        };
        let color = state
            .db
            .tag_metadata()
            .unwrap_or_default()
            .get(&name.to_lowercase())
            .map(|tag| tag.color.trim().to_string())
            .filter(|color| !color.is_empty())
            .unwrap_or_else(|| "#1d5fa7".to_string());
        (Some(name), color)
    };
    match state
        .db
        .set_thread_prefix(thread_id, prefix.as_deref(), &prefix_color, ctx.user_id)
    {
        Ok(Some((slug, _))) => {
            Redirect::to(&state.url(&format!("/threads/{}.{}/", slug, thread_id))).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "set_thread_prefix"),
    }
}

pub(crate) async fn delete_thread_action(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let ctx = match require_moderator_csrf(&state, &headers, &form.csrf_token) {
        Ok(ctx) => ctx,
        Err(resp) => return *resp,
    };
    if !can_moderate_thread(&state, &ctx, thread_id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.delete_thread(thread_id, ctx.user_id) {
        Ok(Some((cat_id, cat_slug))) => {
            Redirect::to(&state.url(&format!("/forums/{}.{}/", cat_slug, cat_id))).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "delete_thread"),
    }
}

pub(crate) async fn delete_post_action(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let post = match state.db.get_post_for_edit(post_id) {
        Ok(Some(post)) => post,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_for_delete"),
    };
    let actor = ctx.actor();
    let can_moderate = can_moderate_post(&state, &ctx, post_id);
    if !can_moderate {
        if !state
            .db
            .can_view_thread(post.thread_id, actor)
            .unwrap_or(false)
        {
            return StatusCode::NOT_FOUND.into_response();
        }
        if post.is_hidden || !actor.can_edit_post(post.author_id, post.thread_locked) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    match state.db.delete_post(post_id, ctx.user_id) {
        Ok(Some((thread_id, slug))) => {
            Redirect::to(&state.url(&format!("/threads/{}.{}/", slug, thread_id))).into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            ui_text(&state).error_discussion_not_found,
        )
            .into_response(),
        Err(err) => db_error_response(&state, err, "delete_post"),
    }
}

pub(crate) async fn edit_post_form(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let start = Instant::now();
    let chrome = load_page_chrome(&state, &headers);
    let actor = chrome.session.actor();
    if actor.user_id.is_none() {
        return Redirect::to(&state.url("/login")).into_response();
    }
    let editable = match state.db.get_post_for_edit(post_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_for_edit"),
    };
    let can_moderate = chrome.session.is_admin
        || chrome.session.is_moderator
        || (chrome.session.is_forum_moderator
            && state
                .db
                .user_moderates_post(chrome.session.user_id.unwrap_or_default(), post_id)
                .unwrap_or(false));
    if !can_moderate {
        if !state
            .db
            .can_view_thread(editable.thread_id, actor)
            .unwrap_or(false)
        {
            return StatusCode::NOT_FOUND.into_response();
        }
        if editable.is_hidden || !actor.can_edit_post(editable.author_id, editable.thread_locked) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let stats = default_stats(&state.db);
    let attachment_max_kb = state.db.forum_extended_settings().upload_max_kb;
    let composer_preview_url = state.url(&format!("/threads/{}/preview-body", editable.thread_id));
    let composer_thread_id = editable.thread_id.to_string();
    let composer_value = editable.body_md.clone();
    let composer_placeholder = chrome.ui.thread_body_placeholder.clone();
    render_html(EditPostTemplate {
        ui: chrome.ui,
        base_path: chrome.base_path,
        active_tab: "trending".into(),
        editable,
        stats,
        attachment_max_kb,
        composer_preview_url,
        composer_draft_url: String::new(),
        composer_thread_id,
        composer_value,
        composer_placeholder,
        site_name: chrome.site_name,
        logo_url: chrome.logo_url,
        is_admin: chrome.session.is_admin,
        account_name: chrome.session.account_name,
        account_avatar_url: chrome.session.account_avatar_url,
        csrf_token: chrome.session.csrf_token,
        render_us: start.elapsed().as_micros(),
    })
}

pub(crate) async fn edit_post_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<EditPostForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let editable = match state.db.get_post_for_edit(post_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_for_edit"),
    };
    let actor = ctx.actor();
    let can_moderate = can_moderate_post(&state, &ctx, post_id);
    if !can_moderate {
        if !state
            .db
            .can_view_thread(editable.thread_id, actor)
            .unwrap_or(false)
        {
            return StatusCode::NOT_FOUND.into_response();
        }
        if editable.is_hidden || !actor.can_edit_post(editable.author_id, editable.thread_locked) {
            return StatusCode::FORBIDDEN.into_response();
        }
        if let Some(remaining_secs) = state.db.posting_mute_remaining_secs(ctx.user_id) {
            return rate_limited_response(
                remaining_secs.max(1) as u64,
                ui_text(&state).error_posting_muted,
            );
        }
    }
    let body = form.body.trim();
    if body.chars().count() < 2 {
        return (StatusCode::BAD_REQUEST, ui_text(&state).error_reply_empty).into_response();
    }
    if body.chars().count() > MAX_THREAD_BODY_CHARS {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    let is_mod_edit = editable.author_id != ctx.user_id;
    let origin = crate::web::forum::seo_public_origin_url(&state, &headers);
    let hold_pending = !can_moderate
        && state
            .db
            .should_hold_for_link_approval(ctx.user_id, false, body, Some(&origin));
    match state.db.update_post_body_with_approval(
        post_id,
        ctx.user_id,
        body,
        is_mod_edit,
        hold_pending,
    ) {
        Ok(Some(_)) => {
            if hold_pending {
                Redirect::to(&state.url("/account?notice=pending_approval")).into_response()
            } else {
                Redirect::to(&state.url(&format!("/posts/{post_id}"))).into_response()
            }
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "update_post_body"),
    }
}

pub(crate) async fn update_signature_action(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<SignatureForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let user_id = ctx.user_id;
    let username = ctx.username;
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return (StatusCode::FORBIDDEN, ui_text(&state).error_csrf_invalid).into_response();
    }
    let sig = form.signature.trim();
    if sig.chars().count() > 160 || sig.chars().any(char::is_control) {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_content_too_long,
        )
            .into_response();
    }
    match state.db.update_user_signature(user_id, sig) {
        Ok(()) => Redirect::to(&state.url(&format!("/u/{username}"))).into_response(),
        Err(err) => db_error_response(&state, err, "update_user_signature"),
    }
}

pub(crate) async fn toggle_bookmark_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "react", REACT_RATE_LIMIT, REACT_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !state
        .db
        .can_interact_with_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.toggle_bookmark(user_id, post_id) {
        Ok(Some(is_bookmarked)) => render_html(BookmarkBtnPartial {
            ui: ui_text(&state),
            base_path: state.base_path.clone(),
            post_id,
            is_bookmarked,
        }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "toggle_bookmark"),
    }
}

pub(crate) async fn report_post_htmx(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return (
            StatusCode::UNAUTHORIZED,
            ui_text(&state).error_sign_in_react,
        )
            .into_response();
    };
    let user_id = ctx.user_id;
    let csrf = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !state.db.validate_csrf(&token, csrf).unwrap_or(false) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    if !state
        .db
        .can_interact_with_post(post_id, ctx.actor())
        .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    match state.db.toggle_post_report(post_id, user_id) {
        Ok(Some(is_reported)) => render_html(ReportBtnPartial {
            ui: ui_text(&state),
            base_path: state.base_path.clone(),
            post_id,
            is_reported,
        }),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "toggle_post_report"),
    }
}

pub(crate) async fn toggle_post_solution_action(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(post_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CsrfOnlyForm>,
) -> Response {
    let Some(token) = session_token(&headers) else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    let Some(ctx) = state.db.session_context(&token).ok().flatten() else {
        return Redirect::to(&state.url("/login")).into_response();
    };
    if !state
        .db
        .validate_csrf(&token, &form.csrf_token)
        .unwrap_or(false)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ip = client_ip(&headers, Some(peer));
    if let Err(retry_after) =
        state
            .rate_limiter
            .check(&ip, "post", POST_RATE_LIMIT, POST_RATE_WINDOW)
    {
        return rate_limited_response(retry_after, ui_text(&state).error_rate_limited);
    }
    let target = match state.db.get_post_solution_target(post_id) {
        Ok(Some(target)) => target,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                ui_text(&state).error_discussion_not_found,
            )
                .into_response();
        }
        Err(err) => return db_error_response(&state, err, "get_post_solution_target"),
    };
    let actor = ctx.actor();
    let can_moderate = can_moderate_post(&state, &ctx, post_id);
    if !can_moderate
        && !state
            .db
            .can_view_thread(target.thread_id, actor)
            .unwrap_or(false)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    if target.post_number <= 1 || target.post_is_hidden {
        return StatusCode::FORBIDDEN.into_response();
    }
    let is_allowed_op =
        !ctx.is_banned && target.thread_author_id == ctx.user_id && !target.thread_is_locked;
    if !can_moderate && !is_allowed_op {
        return StatusCode::FORBIDDEN.into_response();
    }
    match state.db.toggle_post_solution(post_id, ctx.user_id) {
        Ok(Some(_)) => Redirect::to(&state.url(&format!("/posts/{post_id}"))).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => db_error_response(&state, err, "toggle_post_solution"),
    }
}
