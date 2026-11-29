mod db;
mod markdown;
mod models;

use askama::Template;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Form, Router,
};
use serde::Deserialize;
use std::time::Instant;
use tower_http::{compression::CompressionLayer, services::ServeDir};

use crate::db::Db;
use crate::models::{
    Category, ForumStats, NewReplyForm, NewThreadForm, PostView, ReactForm, ReactionCount,
    SearchHit, ThreadDetail, ThreadPreview, ThreadSummary,
};

#[derive(Clone)]
struct AppState {
    db: Db,
}

#[derive(Template)]
#[template(path = "trending.html")]
struct TrendingTemplate {
    active_tab: String,
    page_title: String,
    page_subtitle: String,
    active_category: Option<Category>,
    threads: Vec<ThreadSummary>,
    categories: Vec<Category>,
    stats: ForumStats,
    render_us: u128,
}

#[derive(Template)]
#[template(path = "forums.html")]
struct ForumsTemplate {
    active_tab: String,
    categories: Vec<Category>,
    stats: ForumStats,
    render_us: u128,
}

#[derive(Template)]
#[template(path = "thread.html")]
struct ThreadTemplate {
    active_tab: String,
    thread: ThreadDetail,
    posts: Vec<PostView>,
    sort_by_reactions: bool,
    stats: ForumStats,
    render_us: u128,
}

#[derive(Template)]
#[template(path = "new_thread.html")]
struct NewThreadTemplate {
    active_tab: String,
    categories: Vec<Category>,
    stats: ForumStats,
    selected_category_id: i64,
    render_us: u128,
}

#[derive(Template)]
#[template(path = "partials/preview.html")]
struct PreviewPartial {
    preview: ThreadPreview,
}

#[derive(Template)]
#[template(path = "partials/reactions.html")]
struct ReactionsPartial {
    post_id: i64,
    total_reactions: i64,
    reaction_summary: String,
    reactions: Vec<ReactionCount>,
}

#[derive(Template)]
#[template(path = "partials/post.html")]
struct PostPartial {
    post: PostView,
}

#[derive(Template)]
#[template(path = "partials/search_results.html")]
struct SearchPartial {
    query: String,
    hits: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

#[derive(Deserialize)]
struct NewThreadQuery {
    cat: Option<i64>,
}

#[derive(Deserialize)]
struct ThreadSortQuery {
    view: Option<String>,
}

fn render_html<T: Template>(tmpl: T) -> Response {
    match tmpl.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Template render error: {}", err),
        )
            .into_response(),
    }
}

async fn timing_middleware(req: axum::extract::Request, next: Next) -> Response {
    let start = Instant::now();
    let mut res = next.run(req).await;
    let micros = start.elapsed().as_micros();
    if let Ok(val) = HeaderValue::from_str(&format!("{}us", micros)) {
        res.headers_mut().insert("X-Response-Time", val);
    }
    res
}

fn default_stats(db: &Db) -> ForumStats {
    db.get_stats().unwrap_or(ForumStats {
        total_threads: 0,
        total_posts: 0,
        total_users: 0,
        unanswered_threads: 0,
    })
}

async fn index_trending(State(state): State<AppState>) -> Response {
    let start = Instant::now();
    let threads = state.db.list_trending(None).unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        active_tab: "trending".into(),
        page_title: "Trending".into(),
        page_subtitle: "Active discussions ranked by recent replies and reactions.".into(),
        active_category: None,
        threads,
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn new_posts_page(State(state): State<AppState>) -> Response {
    let start = Instant::now();
    let threads = state.db.list_new_posts().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        active_tab: "new_posts".into(),
        page_title: "New posts".into(),
        page_subtitle: "All discussions ordered by most recent reply.".into(),
        active_category: None,
        threads,
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn unanswered_page(State(state): State<AppState>) -> Response {
    let start = Instant::now();
    let threads = state.db.list_unanswered().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        active_tab: "unanswered".into(),
        page_title: "Unanswered threads".into(),
        page_subtitle: "Questions that have not received a reply yet.".into(),
        active_category: None,
        threads,
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn wikipost_page(State(state): State<AppState>) -> Response {
    let start = Instant::now();
    let threads = state.db.list_wikiposts().unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(TrendingTemplate {
        active_tab: "wikipost".into(),
        page_title: "WikiPost".into(),
        page_subtitle: "Community-maintained guides, specs, and living reference threads.".into(),
        active_category: None,
        threads,
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn forum_list_page(State(state): State<AppState>) -> Response {
    let start = Instant::now();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    render_html(ForumsTemplate {
        active_tab: "forums".into(),
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

fn parse_dot_id(slug_id: &str) -> i64 {
    slug_id
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

fn thread_redirect_url(slug: &str, id: i64, view: Option<&str>) -> String {
    if view == Some("reaction_score") {
        format!("/threads/{}.{}/?view=reaction_score", slug, id)
    } else {
        format!("/threads/{}.{}/", slug, id)
    }
}

async fn category_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
) -> Response {
    let cat_id = parse_dot_id(&slug_id);
    let cat = if cat_id > 0 {
        state.db.get_category_by_id(cat_id).ok().flatten()
    } else {
        state.db.get_category_by_slug(&slug_id).ok().flatten()
    };
    let Some(cat) = cat else {
        return (StatusCode::NOT_FOUND, "Category not found").into_response();
    };
    Redirect::permanent(&cat.url()).into_response()
}

async fn legacy_category_redirect(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Response {
    let Some(cat) = state.db.get_category_by_slug(&slug).ok().flatten() else {
        return (StatusCode::NOT_FOUND, "Category not found").into_response();
    };
    Redirect::permanent(&cat.url()).into_response()
}

async fn category_page(State(state): State<AppState>, Path(slug_id): Path<String>) -> Response {
    let start = Instant::now();
    let cat_id = parse_dot_id(&slug_id);
    let cat = if cat_id > 0 {
        state.db.get_category_by_id(cat_id).ok().flatten()
    } else {
        state.db.get_category_by_slug(&slug_id).ok().flatten()
    };
    let Some(cat) = cat else {
        return (StatusCode::NOT_FOUND, "Category not found").into_response();
    };

    let expected_segment = format!("{}.{}", cat.slug, cat.id);
    if slug_id != expected_segment {
        return Redirect::permanent(&cat.url()).into_response();
    }

    let threads = state.db.list_trending(Some(&cat.slug)).unwrap_or_default();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    let title = cat.name.clone();
    let subtitle = cat.description.clone();
    render_html(TrendingTemplate {
        active_tab: "forums".into(),
        page_title: title,
        page_subtitle: subtitle,
        active_category: Some(cat),
        threads,
        categories,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn thread_page_noslash(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
) -> Response {
    let thread_id = parse_dot_id(&slug_id);
    let Some((id, slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (StatusCode::NOT_FOUND, "Discussion not found").into_response();
    };
    Redirect::permanent(&thread_redirect_url(&slug, id, q.view.as_deref())).into_response()
}

async fn legacy_thread_redirect(
    State(state): State<AppState>,
    Path(id_slug): Path<String>,
    Query(q): Query<ThreadSortQuery>,
) -> Response {
    let thread_id: i64 = id_slug
        .split('-')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let Some((id, slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (StatusCode::NOT_FOUND, "Discussion not found").into_response();
    };
    Redirect::permanent(&thread_redirect_url(&slug, id, q.view.as_deref())).into_response()
}

async fn thread_page(
    State(state): State<AppState>,
    Path(slug_id): Path<String>,
    Query(q): Query<ThreadSortQuery>,
) -> Response {
    let start = Instant::now();
    let thread_id = parse_dot_id(&slug_id);
    let Some((id, canonical_slug)) = state.db.get_thread_canonical(thread_id).ok().flatten() else {
        return (StatusCode::NOT_FOUND, "Discussion not found").into_response();
    };

    let expected_segment = format!("{}.{}", canonical_slug, id);
    if slug_id != expected_segment {
        return Redirect::permanent(&thread_redirect_url(
            &canonical_slug,
            id,
            q.view.as_deref(),
        ))
        .into_response();
    }

    let sort_by_reactions = q.view.as_deref() == Some("reaction_score");
    let Some((thread, posts)) = state
        .db
        .get_thread_and_posts(id, sort_by_reactions)
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "Discussion not found").into_response();
    };
    let stats = default_stats(&state.db);
    render_html(ThreadTemplate {
        active_tab: "trending".into(),
        thread,
        posts,
        sort_by_reactions,
        stats,
        render_us: start.elapsed().as_micros(),
    })
}

async fn new_thread_form(
    State(state): State<AppState>,
    Query(q): Query<NewThreadQuery>,
) -> Response {
    let start = Instant::now();
    let categories = state.db.list_categories().unwrap_or_default();
    let stats = default_stats(&state.db);
    let selected = q
        .cat
        .unwrap_or_else(|| categories.first().map(|c| c.id).unwrap_or(1));
    render_html(NewThreadTemplate {
        active_tab: "new".into(),
        categories,
        stats,
        selected_category_id: selected,
        render_us: start.elapsed().as_micros(),
    })
}

async fn create_thread_action(
    State(state): State<AppState>,
    Form(form): Form<NewThreadForm>,
) -> Response {
    if form.title.trim().len() < 4 || form.body.trim().len() < 4 {
        return (
            StatusCode::BAD_REQUEST,
            "Title and post body must each be at least 4 characters.",
        )
            .into_response();
    }
    let is_wiki = form.is_wiki.as_deref() == Some("on");
    match state.db.create_thread(
        form.category_id,
        &form.author_name,
        &form.title,
        form.prefix.as_deref(),
        &form.body,
        is_wiki,
    ) {
        Ok((id, slug)) => Redirect::to(&format!("/threads/{}.{}/", slug, id)).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", err)).into_response(),
    }
}

async fn add_reply_htmx(
    State(state): State<AppState>,
    Path(thread_id): Path<i64>,
    Form(form): Form<NewReplyForm>,
) -> Response {
    if form.body.trim().len() < 2 {
        return (StatusCode::BAD_REQUEST, "Reply cannot be empty.").into_response();
    }
    match state.db.add_reply(thread_id, &form.author_name, &form.body) {
        Ok(post) => render_html(PostPartial { post }),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", err)).into_response(),
    }
}

async fn react_htmx(
    State(state): State<AppState>,
    Path(post_id): Path<i64>,
    Form(form): Form<ReactForm>,
) -> Response {
    match state.db.react_to_post(post_id, &form.kind) {
        Ok(reactions) => {
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let reaction_summary = crate::db::format_reaction_summary(post_id, total_reactions);
            render_html(ReactionsPartial {
                post_id,
                total_reactions,
                reaction_summary,
                reactions,
            })
        }
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {}", err)).into_response(),
    }
}

async fn preview_htmx(State(state): State<AppState>, Path(thread_id): Path<i64>) -> Response {
    match state.db.get_thread_preview(thread_id).ok().flatten() {
        Some(preview) => render_html(PreviewPartial { preview }),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn search_htmx(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    let query = q.q.unwrap_or_default().trim().to_string();
    let hits = if query.len() >= 2 {
        state.db.search_fts(&query).unwrap_or_default()
    } else {
        Vec::new()
    };
    render_html(SearchPartial { query, hits })
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "neo_forum=info".into()),
        )
        .init();

    let db = Db::open("neo_forum.db").expect("Failed to initialize SQLite database");
    let state = AppState { db };

    let app = Router::new()
        .route("/", get(index_trending))
        .route("/trending", get(index_trending))
        .route("/new-posts", get(new_posts_page))
        .route("/unanswered", get(unanswered_page))
        .route("/wikipost", get(wikipost_page))
        .route("/forums", get(forum_list_page))
        .route("/forums/", get(forum_list_page))
        .route("/forums/{slug_id}", get(category_page_noslash))
        .route("/forums/{slug_id}/", get(category_page))
        .route("/f/{slug}", get(legacy_category_redirect))
        .route("/threads/{slug_id}", get(thread_page_noslash))
        .route("/threads/{slug_id}/", get(thread_page))
        .route("/threads/{id}/reply", post(add_reply_htmx))
        .route("/threads/{id}/preview", get(preview_htmx))
        .route("/d/{id_slug}", get(legacy_thread_redirect))
        .route("/d/{id}/reply", post(add_reply_htmx))
        .route("/new", get(new_thread_form).post(create_thread_action))
        .route("/posts/{id}/react", post(react_htmx))
        .route("/search", get(search_htmx))
        .nest_service("/static", ServeDir::new("static"))
        .layer(middleware::from_fn(timing_middleware))
        .layer(CompressionLayer::new())
        .with_state(state);

    let addr = "127.0.0.1:8080";
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind 127.0.0.1:8080");
    println!("Neo_Forum running at http://{}", addr);
    axum::serve(listener, app).await.unwrap();
}
