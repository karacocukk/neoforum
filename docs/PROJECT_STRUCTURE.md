# Project structure

NeoForum is one Rust package (a library crate `src/lib.rs` plus a thin binary CLI entrypoint `src/main.rs`), organized into focused domain modules. This keeps single-binary deployment simple while keeping every area easy to navigate as the codebase grows.

## Source layout

- `src/main.rs` parses CLI commands (`serve`, `backup`, `restore`, `doctor`) and starts the HTTP server.
- `src/lib.rs` exports the core library modules (`db`, `mail`, `models`, `web`, `ops`, `security`, `permissions`, `i18n`, `markdown`) and subpath URL helpers (`normalize_base_path`, `prefix_url`) for both the binary and integration tests in `tests/`.
- `src/db/` owns SQLite schema setup and persistence queries, split by domain behind a single `Db` type:
  - `src/db/mod.rs` (`Db` core, settings, backup/doctor, shared helpers)
  - `src/db/migrations.rs` (schema creation and versioned `schema_migrations`, `v1`..`v17`)
  - `src/db/users.rs` (authentication, sessions, profiles, account security)
  - `src/db/nodes.rs` (category/forum tree hierarchy and access-permission queries)
  - `src/db/threads.rs` (feeds, discussions, posts, FTS5 search, reactions, bookmarks)
  - `src/db/moderation.rs` (pin/lock/soft-delete/restore/purge, Staff Trash, report queue, warnings/mutes, bans, roles, audit logs, metrics)
  - `src/db/notifications.rs` (personal notifications, unread state, thread follows, forum read markers, reply drafts)
  - `src/db/mail.rs` (mail settings, custom templates, followed-thread email targeting & unsubscribe tokens, auth tokens, delivery logs)
  - `src/db/tests.rs` (database unit tests)
- `src/mail/` owns outgoing email delivery:
  - `src/mail/mod.rs` (`MailSettings`, provider normalization, token hashing, `send_email` dispatcher)
  - `src/mail/providers.rs` (SMTP + Resend, Postmark, Mailgun, SendGrid, Brevo, and MailerSend APIs)
  - `src/mail/templates.rs` (default EN/TR HTML email templates, variable escaping, plaintext fallback)
- `src/models/` contains domain data structures shared across persistence and rendering (`mod.rs`, `forum.rs`, `user.rs`, `admin.rs`).
- `src/web/` owns HTTP routing, handlers, forms, and Askama view models:
  - `src/web/routes.rs` (modular Axum sub-routers: forum, account, auth, admin)
  - `src/web/context.rs` (shared `AppState`, session/CSRF/locale helpers, middlewares)
  - `src/web/forum.rs` (public feeds, categories, threads, profiles, bookmarks, `/sitemap.xml`)
  - `src/web/actions.rs` (posting, replies, editing, reactions, reports, search, HTMX endpoints)
  - `src/web/account.rs` (`/account/*` profile, JSON data export, account deletion, security, email verification resend, notifications, sessions, `/email/unsubscribe`)
  - `src/web/auth.rs` (`/login`, `/register`, `/logout`, `/forgot-password`, `/reset-password`, `/verify-email`)
  - `src/web/install.rs` (`/install` first-run setup wizard)
  - `src/web/admin/` (`mod.rs` dashboard/settings/system, `forums.rs`, `members.rs`, `moderation.rs`, `email.rs`)
  - `src/web/forms.rs` and `src/web/templates.rs` (request payloads and Askama template structs)
- `src/markdown.rs` converts and sanitizes user-authored Markdown.
- `src/permissions.rs` owns the centralized `Actor` role and authorization helpers.
- `src/ops.rs` owns verified online SQLite backup (`VACUUM INTO`), coordinated `.tar.gz` full-archive (SQLite + `uploads/`) backup and restore with automatic rollback copies, and `doctor` diagnostics.
- `src/security.rs` owns HTTP security headers, constant-time token helpers, pre-authentication CSRF cookies, upload validation, and rate limiting.
- `src/i18n.rs` loads the selected locale and formats language-dependent dates and counts.
- `tests/` contains full end-to-end HTTP integration tests (`tests/http_lifecycle.rs`).

## Templates, locales, and static assets

- `templates/forum/` holds public forum layouts and pages (`layout.html`, `trending.html`, `forums.html`, `thread.html`, `new_thread.html`, `edit_post.html`, `profile.html`).
- `templates/admin/` holds the 8-section administration console (`layout.html`, `dashboard.html`, `settings.html`, `security.html`, `email.html`, `forums.html`, `members.html`, `moderation.html`, `system.html`).
- `templates/auth/` holds installation, authentication, and email preference screens (`access.html`, `install.html`, `forgot_password.html`, `reset_password.html`, `verify_email.html`, `unsubscribe.html`).
- `templates/account/` holds signed-in member settings (`profile.html`, `security.html`, `bookmarks.html`, `notifications.html`).
- `templates/partials/` holds reusable HTMX fragments and shared SVG icons (`post.html`, `pagination.html`, `reactions.html`, `bookmark_btn.html`, `report_btn.html`, `preview.html`, `search_results.html`, `reply_tool_icon.html`, `social_icon.html`).
- `static/css/` separates design tokens (`tokens.css`), shared UI widgets (`components.css`), public forum styles (`forum.css`), administration console styles (`admin.css`), and auth/installer styles (`auth.css`).
- `static/js/` holds browser scripts (`htmx.min.js`, `admin.js`, `admin_navigation.js`, `password_ui.js`, `logo_upload.js`, `installer.js`).
- `static/img/` holds bundled UI images. User-uploaded logos, avatars, and post images live in the persistent uploads directory beside the database by default; `static/uploads/` remains a read-only fallback for legacy files.
- `locales/en.json` and `locales/tr.json` contain user-facing interface copy.

## Adding interface text

1. Add a stable `snake_case` key with a complete English value to `locales/en.json`.
2. Add the same key to `locales/tr.json` with a natural Turkish value. Keep key sets and value types in sync.
3. Add the field to `UiText` in `src/i18n.rs` using `String` for text or `Vec<String>` for lists.
4. Use `ui.key_name` in Askama templates. Keep language choice out of template copy; templates should express layout, while locale files supply wording.
5. Put formatting logic that changes with language in `src/i18n.rs`, not in database queries.

The locale files are embedded in the binary at compile time. A changed translation therefore takes effect after rebuilding and restarting NeoForum.

## Working on a change

- Place new features inside their matching domain module (`src/db/<domain>.rs`, `src/web/<domain>.rs` or `src/web/admin/<domain>.rs`, `templates/<area>/`, and the relevant CSS file in `static/css/`).
- Avoid adding new route handlers or data types into `src/main.rs`; mount new sub-routers in `src/web/routes.rs`.
- Add integration tests for new end-to-end flows under `tests/`.
- Update the relevant documentation when a user-facing behavior or project boundary changes.
- Before opening a pull request, run `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `git diff --check`.
