# NeoForum

A lightweight, single-binary, classic high-density forum engine written from scratch in **Rust** (`Axum 0.8` + `Askama` compile-time SSR + `SQLite WAL/FTS5` + `HTMX`).

Built for people who still miss the speed, readability, and information density of classic discussion boards, without needing 4 GB of RAM, heavy runtimes, Postgres, Redis, or a bloated JS SPA bundle.

> **Status: Early v0.1 prototype (work in progress).** Core SSR rendering, SQLite FTS5 search, threads, replies, quoting, reactions, and canonical URL routing work out of the box. Authentication, moderation tools, and pagination are next on the roadmap. Feedback and PRs are very welcome.

## Screenshots

### Trending & Discussion List
![NeoForum Trending View](docs/trending.png)

### Thread View (Quotes, Hardware Signatures & Reaction Sorting)
![NeoForum Thread View](docs/thread.png)

## Why Rust + SQLite + SSR?

- **Zero external services:** `rusqlite` bundles SQLite directly into the binary with WAL mode and FTS5 full-text search enabled. No Docker Compose stack required to get started.
- **Sub-2ms server-side rendering:** Askama compiles HTML templates directly into Rust code at build time. Pages render in ~1-3 ms locally and ship clean semantic HTML to browsers and crawlers.
- **Minimal client JavaScript:** HTMX handles instant FTS5 search, live post replies, reaction updates, and desktop thread hover previews without a frontend build step or node_modules.
- **Classic forum ergonomics:**
  - Canonical SEO-friendly URLs: `/threads/{slug}.{id}/` and `/forums/{slug}.{id}/` with automatic `HTTP 308` permanent redirects when slugs change or trailing slashes are omitted, plus `<link rel="canonical">`.
  - Time-decay Trending feed that also surfaces unanswered questions so new posts do not get buried.
  - Thread-level `Sort by reaction score` (keeps the original post pinned at `#1` and ranks replies by reaction score).
  - Markdown rendering via `pulldown-cmark` sanitized through `ammonia`, with styled attribution quote boxes (`Author said: ↑`), collapsible long quotes, hardware signatures, and one-click `+ Quote` insertion.
  - Light mode by default with an understated dark mode and wide-layout toggle.

## Quick Start

Requires Rust 1.78+ (tested on Rust 1.100).

```bash
git clone https://github.com/karacocukk/neoforum.git
cd neoforum
cargo run --release
```

Open **http://127.0.0.1:8080** in your browser. On first launch, `neo_forum.db` is automatically created and populated with sample discussions so you can explore right away.

## Tech Stack

| Layer | Crate / Tool |
| --- | --- |
| HTTP & Routing | `axum 0.8`, `tokio`, `tower-http` (gzip compression, static files) |
| Templating | `askama 0.12` (compile-time checked HTML templates) |
| Database & Search | `rusqlite 0.32` (bundled SQLite, WAL mode, FTS5 BM25 search) |
| Markdown & Safety | `pulldown-cmark 0.12` + `ammonia 4` HTML sanitizer |
| Interactivity | `HTMX 2` + ~100 lines of vanilla JS |

## Project Structure

```text
src/
  main.rs       # Axum router, canonical 308 redirects, HTMX handlers
  db.rs         # SQLite schema, WAL/FTS5 setup, queries, seed data
  models.rs     # Domain structs and URL helpers
  markdown.rs   # GFM rendering, ammonia sanitization, quote formatting
templates/
  layout.html   # 3-tier header, sub-nav, live search, theme/width toggles
  trending.html # Tabbed thread list with category filter popover
  forums.html   # Classic forum directory
  thread.html   # Thread detail, reaction sorting, quick reply
  partials/     # HTMX fragments (post card, reactions, hover preview, search)
static/
  app.css       # Editorial light/dark stylesheet
```

## Roadmap

- [ ] Real user accounts & authentication (Argon2id password hashing, HttpOnly sessions, CSRF protection)
- [ ] Moderation tools (Admin/Mod roles, lock/pin/move/delete threads, report queue)
- [ ] Pagination (`/threads/{slug}.{id}/page-2`)
- [ ] Dynamic `sitemap.xml`, RSS feeds, and `DiscussionForumPosting` JSON-LD
- [ ] Image attachments with automatic WebP resizing
- [ ] CLI flags & environment config (`--bind`, `--db`, optional seed toggle)

## About

NeoForum is a side project by [karacocukk](https://github.com/karacocukk), who also builds [NeoTiler](https://getneotiler.com), a native macOS window manager written in Swift.

## License

MIT License. See [LICENSE](LICENSE) for details.
