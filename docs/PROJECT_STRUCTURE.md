# Project structure

NeoForum is one Rust package (a library crate `src/lib.rs` plus a thin binary CLI entrypoint `src/main.rs`), organized into focused domain modules. This keeps single-binary deployment simple while keeping every area easy to navigate as the codebase grows.

## Source layout

- `src/main.rs` parses CLI commands (`serve`, `backup`, `restore`, `doctor`) and starts the HTTP server.
- `src/lib.rs` exports the core library modules (`db`, `mail`, `models`, `web`, `ops`, `security`, `permissions`, `i18n`, `markdown`) and subpath URL helpers (`normalize_base_path`, `prefix_url`) for both the binary and integration tests in `tests/`.
- `src/db/` owns SQLite schema setup and persistence queries, split by domain behind a single `Db` type:
  - `src/db/mod.rs` (`Db` core, settings, backup/doctor, shared helpers)
  - `src/db/migrations.rs` (schema creation and versioned `schema_migrations`, `v1`..`v23`)
  - `src/db/users.rs` (authentication, sessions, profiles, account security)
  - `src/db/nodes.rs` (category/forum tree hierarchy and access-permission queries)
  - `src/db/threads.rs` (feeds, discussions, posts, solved-thread accepted answers, FTS5 search, reactions, bookmarks)
  - `src/db/tags.rs` (tag metadata, tag-name discovery, rename/delete, tag filtering support)
  - `src/db/moderation.rs` (pin/lock/soft-delete/restore/purge, thread prefixes, Staff Trash, report queue, warnings/mutes, bans, roles, audit logs, metrics)
  - `src/db/notifications.rs` (personal notifications, unread state, thread follows, forum read markers, reply drafts)
  - `src/db/mail.rs` (mail settings, custom templates, followed-thread email targeting & unsubscribe tokens, auth tokens, delivery logs)
  - `src/db/tests.rs` (database unit tests)
- `src/mail/` owns outgoing email delivery:
  - `src/mail/mod.rs` (`MailSettings`, provider normalization, token hashing, `send_email` dispatcher)
  - `src/mail/providers.rs` (SMTP + Resend, Postmark, Mailgun, SendGrid, Brevo, and MailerSend APIs)
  - `src/mail/templates.rs` (default EN/TR HTML email templates, variable escaping, plaintext fallback)
- `src/models/` contains domain data structures shared across persistence and rendering (`mod.rs`, `forum.rs`, `user.rs`, `admin.rs`).
- `src/web/` owns HTTP routing, handlers, forms, and Askama view models:
  - `src/web/routes.rs` (modular Axum sub-routers: forum, account, auth, admin, plus the short `/i/{id}` attachment route)
  - `src/web/context.rs` (shared `AppState`, session/CSRF/locale helpers, middlewares)
  - `src/web/forum.rs` (public feeds, categories, threads, tags, profiles, bookmarks, `/robots.txt`, `/rss.xml`, per-forum `/forums/{slug}.{id}/rss.xml`, `/sitemap.xml`)
  - `src/web/actions.rs` (posting, replies, editing, accepted-solution toggles, reactions, reports, search, authenticated POST live previews, attachment uploads and `/i/{id}` serving, HTMX endpoints)
  - `src/web/account.rs` (`/account/*` profile, JSON data export, account deletion, security, email verification resend, notifications, sessions, `/email/unsubscribe`)
  - `src/web/auth.rs` (`/login`, `/register`, `/logout`, `/forgot-password`, `/reset-password`, `/verify-email`)
  - `src/web/install.rs` (`/install` first-run setup wizard)
  - `src/web/admin/` (`mod.rs` dashboard, settings groups, security, system, and shared admin helpers; `forums.rs`, `members.rs`, `moderation.rs`, `email.rs`, `tags.rs`)
  - `src/web/forms.rs` and `src/web/templates.rs` (request payloads and Askama template structs)
- `src/markdown.rs` converts and sanitizes user-authored Markdown.
- `src/permissions.rs` owns the centralized `Actor` role and authorization helpers.
- `src/ops.rs` owns verified online SQLite backup (`VACUUM INTO`), coordinated `.tar.gz` full-archive (SQLite + `uploads/`) backup and restore with automatic rollback copies, and `doctor` diagnostics.
- `src/security.rs` owns HTTP security headers, constant-time token helpers, pre-authentication CSRF cookies, hardened reverse-proxy IP extraction and rate limiting, and configurable image uploads: per-file limits, EXIF/metadata stripping via re-encoding, optional lossy WebP conversion with longest-edge downscaling, an 80-megapixel header guard that runs before any decode, and short attachment-id resolution.
- `src/i18n.rs` loads the selected locale and formats language-dependent dates and counts.
- `tests/` contains full end-to-end HTTP integration tests (`tests/http_lifecycle.rs`).

## Deployment files

- `docker-compose.yml` (repository root) builds the container, binds `127.0.0.1:8080` for a local TLS proxy, keeps the database and uploads in the `neoforum_data` volume, and includes a health check.
- `deploy/neoforum.service` is the systemd unit referenced from `docs/DEPLOYMENT.md`; it stores data under `/var/lib/neoforum` and enables secure cookies plus trusted-proxy IPs.
- `deploy/Caddyfile.example` and `deploy/nginx.conf.example` are reverse-proxy examples, including the nginx upload body cap and a commented subpath mount for `NEOFORUM_BASE_PATH`.

## Templates, locales, and static assets

- `templates/forum/` holds public forum layouts and pages (`layout.html`, `trending.html`, `category.html`, `forums.html`, `thread.html`, `tags.html`, `new_thread.html`, `edit_post.html`, `profile.html`, `not_found.html`).
- `templates/admin/` holds the 8-section administration console: `layout.html` (expandable sidebar groups with deep links), `dashboard.html`, one shell per area (`settings.html`, `security.html`, `email.html`, `forums.html`, `members.html`, `moderation.html`, `system.html`, `tags.html` for the tag manager), `member_forum_moderation.html` for the per-member forum-scope editor, and `templates/admin/settings/` where every screen lives in its own partial:
  - `settings/general/` → `identity.html`, `navigation.html`, `policies.html`, `marketing.html`
  - `settings/security/` → `overview.html`, `turnstile.html`
  - `settings/email/` → `provider.html`, `test.html`, `templates.html`, `logs.html`
  - `settings/moderation/` → `reports.html`, `trash.html`, `audit.html`
  - `settings/system/` → `overview.html`, `diagnostics.html`, `ops.html`
- `templates/auth/` holds installation, authentication, and email preference screens (`access.html`, `install.html`, `forgot_password.html`, `reset_password.html`, `verify_email.html`, `unsubscribe.html`).
- `templates/account/` holds signed-in member settings (`profile.html`, `security.html`, `bookmarks.html`, `notifications.html`).
- `templates/partials/` holds reusable HTMX fragments and shared SVG icons (`account_nav.html`, `post.html`, `thread_row.html`, `pagination.html`, `reactions.html`, `bookmark_btn.html`, `report_btn.html`, `preview.html`, `search_results.html`, `reply_composer.html`, `reply_tool_icon.html`, `social_icon.html`).
- `static/css/` separates design tokens (`tokens.css`), shared UI widgets (`components.css`), public forum styles (`forum.css`), administration console styles (`admin.css`), and auth/installer styles (`auth.css`).
- `static/js/` holds browser scripts (`htmx.min.js`, `forum.js`, `forum_picker.js`, `thread_editor.js`, `admin.js`, `admin_navigation.js`, `password_ui.js`, `logo_upload.js`, `theme_init.js`, `analytics.js`, `auth_token.js`, `installer.js`, `prefix_tags.js`).
- `static/img/` holds bundled UI images. User-uploaded logos, avatars, and post images live in the persistent uploads directory beside the database by default; `static/uploads/` remains a read-only fallback for legacy files.
- `locales/en.json` and `locales/tr.json` contain user-facing interface copy.

## Admin settings screens

Every settings area is a thin shell that renders exactly one section partial, selected by a route segment. The sidebar is the primary navigation: each area is an expandable `<details>` group whose sub-items link to a concrete screen, and the open group matches the current page.

| Screen | Route | Shell | Partial |
| --- | --- | --- | --- |
| Forum identity | `/admin/settings/general/identity` | `settings.html` | `settings/general/identity.html` |
| Navigation & links | `/admin/settings/general/navigation` | `settings.html` | `settings/general/navigation.html` |
| Membership & uploads | `/admin/settings/general/policies` | `settings.html` | `settings/general/policies.html` |
| Announcement & analytics | `/admin/settings/general/marketing` | `settings.html` | `settings/general/marketing.html` |
| Security overview | `/admin/settings/security/overview` | `security.html` | `settings/security/overview.html` |
| Cloudflare Turnstile | `/admin/settings/security/turnstile` | `security.html` | `settings/security/turnstile.html` |
| Mail provider | `/admin/settings/email/provider` | `email.html` | `settings/email/provider.html` |
| Test delivery | `/admin/settings/email/test` | `email.html` | `settings/email/test.html` |
| Email templates | `/admin/settings/email/templates` | `email.html` | `settings/email/templates.html` |
| Delivery logs | `/admin/settings/email/logs` | `email.html` | `settings/email/logs.html` |
| Report queue | `/admin/settings/moderation/reports` | `moderation.html` | `settings/moderation/reports.html` |
| Staff Trash | `/admin/settings/moderation/trash` | `moderation.html` | `settings/moderation/trash.html` |
| Audit log | `/admin/settings/moderation/audit` | `moderation.html` | `settings/moderation/audit.html` |
| System overview | `/admin/settings/system/overview` | `system.html` | `settings/system/overview.html` |
| Diagnostics | `/admin/settings/system/diagnostics` | `system.html` | `settings/system/diagnostics.html` |
| Backup & operations | `/admin/settings/system/ops` | `system.html` | `settings/system/ops.html` |

Behavior to keep in mind when extending the console:

- `GET /admin/settings` redirects to `/admin/settings/general/identity`; legacy `/admin/settings/{group}` links redirect to `/admin/settings/general/{group}`.
- The older single-page URLs (`/admin/security`, `/admin/email`, `/admin/moderation`, `/admin/system`) still answer `200` and render the first screen of their area, so existing bookmarks keep working.
- Settings screens render their card always open; collapsible `<details>` behavior exists only in the sidebar groups.
- General settings share one `POST /admin/settings` form with a hidden `group` field that round-trips the active screen; the other areas keep their existing endpoints (`/admin/security/settings`, `/admin/email/*`, moderation actions, `/admin/system/*`).
- Adding a setting inside an existing area means editing only that partial; adding a new area means adding its shell branch, template struct field (`settings_section`), handler wrapper, and route.
- A moderator without admin rights cannot open the audit screen; `/admin/settings/moderation/audit` redirects them to the report queue.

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
