use super::{
    parse_checkbox, parse_optional_id, require_admin_post, require_admin_session,
    resolve_error_text, resolve_notice_text,
};
use crate::{
    db::NodeInput,
    permissions::{normalize_view_access, normalize_write_access},
    web::{context::*, forms::*, templates::*},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Form,
};

fn valid_node_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 500
        && !trimmed.chars().any(char::is_control)
        && (trimmed.starts_with("https://")
            || trimmed.starts_with("http://")
            || trimmed.starts_with('/'))
}

pub(crate) async fn admin_forums_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AdminNoticeQuery>,
) -> Response {
    let (_token, ctx) = match require_admin_session(&state, &headers) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let ui = ui_text(&state);
    let (site_name, logo_url) = branded(&state);
    let categories = state.db.list_categories().unwrap_or_default();
    let open_reports_count = state
        .db
        .admin_dashboard_metrics()
        .map(|m| m.open_reports + m.pending_approvals)
        .unwrap_or(0);
    let notice_text = resolve_notice_text(&ui, query.notice.as_deref());
    let error_text = resolve_error_text(&ui, query.err.as_deref());
    render_html(AdminForumsTemplate {
        ui,
        base_path: state.base_path.clone(),
        section: "forums".into(),
        site_name,
        logo_url,
        admin_name: ctx.username,
        csrf_token: ctx.csrf_token,
        open_reports_count,
        notice_text,
        error_text,
        categories,
    })
}

pub(crate) async fn admin_create_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NewCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let name = form.name.trim();
    let description = form.description.trim();
    let node_type = match form.node_type.as_deref() {
        Some("category") => "category",
        Some("link") => "link",
        _ => "forum",
    };
    let slug_src = form
        .custom_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    if name.is_empty()
        || name.len() > 80
        || description.len() > 300
        || crate::markdown::slugify(slug_src).is_empty()
    {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_category_invalid,
        )
            .into_response();
    }
    let link_url = form.link_url.as_deref().unwrap_or("").trim();
    if node_type == "link" && !valid_node_link_url(link_url) {
        return Redirect::to(&state.url("/admin/forums?err=invalid_link_url")).into_response();
    }
    let sort_order = form
        .sort_order
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|v| v.clamp(0, 9999));
    let allow_posting = parse_checkbox(
        form.allow_posting.as_deref(),
        form.allow_posting_present.as_deref(),
        true,
    );
    let view_access = normalize_view_access(form.view_access.as_deref().unwrap_or("everyone"));
    let post_access = match form.post_access.as_deref() {
        Some(raw) if !raw.trim().is_empty() => normalize_write_access(raw),
        _ => {
            if allow_posting {
                "members"
            } else {
                "staff"
            }
        }
    };
    let reply_access = normalize_write_access(form.reply_access.as_deref().unwrap_or("members"));
    let subnav_label = form.subnav_label.as_deref().unwrap_or("").trim();
    if subnav_label.chars().count() > 32 || subnav_label.chars().any(char::is_control) {
        return (
            StatusCode::BAD_REQUEST,
            ui_text(&state).error_category_invalid,
        )
            .into_response();
    }
    let input = NodeInput {
        node_type,
        parent_id: parse_optional_id(form.parent_id.as_deref()),
        name,
        custom_slug: form.custom_slug.as_deref(),
        description,
        sort_order,
        display_in_list: parse_checkbox(
            form.display_in_list.as_deref(),
            form.display_in_list_present.as_deref(),
            true,
        ),
        allow_posting: post_access == "members",
        view_access,
        post_access,
        reply_access,
        link_url,
        subnav_enabled: parse_checkbox(
            form.subnav_enabled.as_deref(),
            form.subnav_enabled_present.as_deref(),
            false,
        ),
        subnav_label,
        subnav_order: form
            .subnav_order
            .as_deref()
            .and_then(|value| value.trim().parse::<i64>().ok())
            .unwrap_or_else(|| sort_order.unwrap_or(0))
            .clamp(0, 99999),
    };
    match state.db.create_node(ctx.user_id, &input) {
        Ok(_) => Redirect::to(&state.url("/admin/forums?notice=category_created")).into_response(),
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            (StatusCode::CONFLICT, ui_text(&state).error_category_exists).into_response()
        }
        Err(err) => {
            tracing::error!(?err, "failed to create node");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ui_text(&state).error_category_create,
            )
                .into_response()
        }
    }
}

pub(crate) async fn admin_update_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<EditCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let name = form.name.trim();
    let description = form.description.trim();
    let node_type = match form.node_type.as_deref() {
        Some("category") => "category",
        Some("link") => "link",
        _ => "forum",
    };
    let slug_src = form
        .custom_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    if name.is_empty()
        || name.len() > 80
        || description.len() > 300
        || crate::markdown::slugify(slug_src).is_empty()
    {
        return Redirect::to(&state.url("/admin/forums?err=category_invalid")).into_response();
    }
    let link_url = form.link_url.as_deref().unwrap_or("").trim();
    if node_type == "link" && !valid_node_link_url(link_url) {
        return Redirect::to(&state.url("/admin/forums?err=invalid_link_url")).into_response();
    }
    let sort_order = form
        .sort_order
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|v| v.clamp(0, 9999));
    let allow_posting = parse_checkbox(
        form.allow_posting.as_deref(),
        form.allow_posting_present.as_deref(),
        true,
    );
    let view_access = normalize_view_access(form.view_access.as_deref().unwrap_or("everyone"));
    let post_access = match form.post_access.as_deref() {
        Some(raw) if !raw.trim().is_empty() => normalize_write_access(raw),
        _ => {
            if allow_posting {
                "members"
            } else {
                "staff"
            }
        }
    };
    let reply_access = normalize_write_access(form.reply_access.as_deref().unwrap_or("members"));
    let subnav_label = form.subnav_label.as_deref().unwrap_or("").trim();
    if subnav_label.chars().count() > 32 || subnav_label.chars().any(char::is_control) {
        return Redirect::to(&state.url("/admin/forums?err=category_invalid")).into_response();
    }
    let input = NodeInput {
        node_type,
        parent_id: parse_optional_id(form.parent_id.as_deref()),
        name,
        custom_slug: form.custom_slug.as_deref(),
        description,
        sort_order,
        display_in_list: parse_checkbox(
            form.display_in_list.as_deref(),
            form.display_in_list_present.as_deref(),
            true,
        ),
        allow_posting: post_access == "members",
        view_access,
        post_access,
        reply_access,
        link_url,
        subnav_enabled: parse_checkbox(
            form.subnav_enabled.as_deref(),
            form.subnav_enabled_present.as_deref(),
            false,
        ),
        subnav_label,
        subnav_order: form
            .subnav_order
            .as_deref()
            .and_then(|value| value.trim().parse::<i64>().ok())
            .unwrap_or_else(|| sort_order.unwrap_or(0))
            .clamp(0, 99999),
    };
    match state.db.update_node(ctx.user_id, category_id, &input) {
        Ok(Ok(_)) => {
            Redirect::to(&state.url("/admin/forums?notice=category_updated")).into_response()
        }
        Ok(Err("cycle")) => {
            Redirect::to(&state.url("/admin/forums?err=node_cycle")).into_response()
        }
        Ok(Err("has_threads")) => {
            Redirect::to(&state.url("/admin/forums?err=node_has_threads_type")).into_response()
        }
        Ok(Err(_)) => {
            Redirect::to(&state.url("/admin/forums?err=category_invalid")).into_response()
        }
        Err(rusqlite::Error::SqliteFailure(_, _)) => {
            Redirect::to(&state.url("/admin/forums?err=category_exists")).into_response()
        }
        Err(err) => db_error_response(&state, err, "update_node"),
    }
}

pub(crate) async fn admin_move_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ReorderCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let dir = if form.direction == "down" {
        "down"
    } else {
        "up"
    };
    match state.db.move_category_order(ctx.user_id, category_id, dir) {
        Ok(_) => {
            Redirect::to(&state.url("/admin/forums?notice=category_reordered")).into_response()
        }
        Err(err) => db_error_response(&state, err, "move_category_order"),
    }
}

pub(crate) async fn admin_delete_category(
    State(state): State<AppState>,
    Path(category_id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteCategoryForm>,
) -> Response {
    let ctx = match require_admin_post(&state, &headers, &form.csrf_token) {
        Ok(c) => c,
        Err(resp) => return *resp,
    };
    let move_to = form
        .move_to_category_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok());
    match state.db.delete_category(ctx.user_id, category_id, move_to) {
        Ok(Ok(())) => {
            Redirect::to(&state.url("/admin/forums?notice=category_deleted")).into_response()
        }
        Ok(Err(_)) => {
            Redirect::to(&state.url("/admin/forums?err=category_has_threads")).into_response()
        }
        Err(err) => db_error_response(&state, err, "delete_category"),
    }
}

#[cfg(test)]
mod tests {
    use super::valid_node_link_url;

    #[test]
    fn validates_node_link_urls() {
        assert!(valid_node_link_url(
            "https://github.com/karacocukk/neoforum"
        ));
        assert!(valid_node_link_url("/guides"));
        assert!(valid_node_link_url("/wikipost"));
        assert!(!valid_node_link_url("javascript:alert(1)"));
        assert!(!valid_node_link_url(""));
    }
}
