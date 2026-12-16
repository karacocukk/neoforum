# NeoForum Roadmap

NeoForum aims to be a free, self-hosted forum engine that gives communities a fast, dependable place for discussion. The 1.0 release focuses on the core forum and safe operator workflows; importer adapters and extension infrastructure are separate follow-up projects.

This roadmap is a direction, not a promise that every item belongs in the core. The core should provide a secure, reliable forum foundation. Community-specific features can be delivered as extensions once the extension API is stable.

## Product principles

- Free and self-hostable, with a straightforward installation and upgrade path.
- Fast, readable, information-dense pages that work well on mobile and desktop.
- Safe defaults for authentication, permissions, user content, and administration.
- Reliable backups, upgrades, and data portability before stable release.
- A small, supportable core with a clear compatibility and release policy.
- Revisit migration adapters when a specific source platform is selected.

## Phase 0 — Prototype foundation

Current work includes server-rendered pages, categories, threads, replies, quoting, reactions, SQLite FTS5 search, canonical URLs, and a first-run installer. Fresh installations start with no seeded users, forums, or discussions.

- [x] Establish a single-binary Rust/Axum/Askama/SQLite prototype.
- [x] Implement initial thread, reply, category, reaction, and search flows.
- [x] Publish the repository and invite community feedback and pull requests.
- [x] Document current limitations, intended product scope, and project structure.
- [x] Remove bundled demo discussions and hardcoded example identities from runtime; add a first-run installer for forum identity and the initial administrator.
- [x] Add basic administrator-managed forum/category creation so a fresh installation can be configured with real data.
- [x] Add English and Turkish interface localization, selectable during setup and changeable in the admin panel.
- [x] Add member registration, login, logout, and authenticated topic/reply posting.
- [x] Replace silent database-error fallbacks on user-facing pages with observable, useful error handling.
- [x] Add configuration for bind address, database path, and health checks (`NEOFORUM_BIND`, `NEOFORUM_DB`, `/healthz`).

## Phase 1 — Secure, usable first real forum

### Accounts and identity

- [x] Registration, login, and logout; email verification and resend flows included when mail delivery is enabled.
- [x] Secure password storage using Argon2id; reject common and account-contextual passwords with zxcvbn scoring at installation, registration, reset, and password change.
- [x] One-time, expiring password-reset and email-verification tokens (SHA-256 hashed at rest, automatic session revocation on reset); new links carry tokens in URL fragments and submit them by POST, while GET remains read-only.
- [x] User profiles (`/u/{username}`), constrained username changes, custom PNG/JPEG/WebP avatar uploads, bio, location, HTTPS website, editable signature, join date, activity lists, and `/account/security` (verified email/password changes & revoking other device sessions).
- [x] Account deletion and user-data export: export profile, posts, bookmarks, reactions, followed threads, and notifications as JSON; account deletion requires the current password, anonymizes the account while preserving discussion posts, removes sessions/tokens/profile data, and protects the last administrator.

### Sessions and web security

- [x] Server-managed sessions with random identifiers, server-side expiry, and logout revocation.
- [x] Revoke existing browser sessions on login/registration, rotate/revoke sessions on privilege changes and bans, and clean up expired sessions.
- [x] Secure cookie defaults: `HttpOnly`, `SameSite=Strict`, and opt-in HTTPS `Secure`, `__Secure-` cookie names, and HSTS via `NEOFORUM_COOKIE_SECURE=1`.
- [x] HTTPS deployment guidance and trusted reverse-proxy configuration (`docs/DEPLOYMENT.md`, `NEOFORUM_COOKIE_SECURE=1`, `NEOFORUM_TRUST_PROXY=1`).
- [x] Complete CSRF coverage for `/install`, `/login`, `/admin/login`, `/register`, and all authenticated state-changing browser requests using constant-time verification.
- [x] Add centralized server-side authorization checks (`src/permissions.rs`) across posting, editing, moderation, and administration.
- [x] Safe Markdown rendering and sanitization (`ammonia`, `http`/`https`/`mailto` schemes, `rel="ugc nofollow noopener noreferrer"` on external links).
- [x] Input validation and size limits for forms, search, URLs, passwords, and global 64 KB request bodies.
- [x] Rate limits for login, registration, install, search, posting, and reactions (`429 Too Many Requests` with `Retry-After`).
- [x] Security headers (`CSP`, `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy`, HSTS under HTTPS) and safe error responses; CSP blocks inline scripts, uses per-response nonces for JSON-LD, and sensitive responses use `Cache-Control: no-store`.
- [x] Publish `docs/SECURITY.md` with a vulnerability reporting process.
- [x] Use OWASP ASVS 5.0.0 as an internal security review checklist (`docs/ASVS_REVIEW.md`); requirement-level evidence and deployment checks remain release gates.

### Roles, permissions, and moderation

- [x] User roles for administrators, moderators, members, and guests (`is_admin`, `is_moderator`, `is_banned`, manageable in `/admin` and `/u/{username}`).
- [x] A centralized permission model (`src/permissions.rs`) for posting, editing, moderation, banning, and administration.
- [x] Category-level visibility (`everyone`, `members`, `staff`, `admin`) and thread/reply posting permissions (`members`, `staff`, `admin`, `locked`), enforced across feeds, search, profiles, and direct routes.
- [x] Permission checks enforced server-side in handlers and database helpers, never only in templates or client code.
- [x] Keep guest controls aligned with authorization: hide Report, reactions, Bookmark, Quote, and Reply from guests; hide Quote/Reply when the viewer cannot reply; enforce category posting permission before showing thread creation controls.
- [x] Prevent non-moderators from reacting to, reporting, or bookmarking hidden posts in both the interface and server handlers.
- [x] Report queue (`post_reports`, `/admin` review with resolve/dismiss + audit log) and moderator hide/restore controls for posts.
- [x] Let moderators view and resolve reports without granting access to unrelated admin settings.
- [x] Correct the category-edit form action so it targets the registered route.
- [x] Lock, pin, edit, and delete threads/replies; add moderator hide/restore for posts.
- [x] Move threads between forums with moderator authorization and audit logging.
- [x] Add recoverable soft deletion for threads and replies: move deleted content to a staff-visible trash, preserve IDs and permalink behavior, and support restoration.
- [x] Keep thread deletion unavailable to regular members; make their reply deletions recoverable, and reserve permanent purge for admins with an audit trail.
- [x] Add forum-scoped moderator assignments through the Members & Roles console, backed by the `forum_moderators` table; scoped moderators only see and act on their assigned forums, while global moderators and administrators keep all-forum access.
- Forum-scoped moderators currently receive the standard moderation action set for their assigned forums. Per-action grants are intentionally deferred to the post-1.0 core work below.
- [x] Account bans and unbans with immediate session revocation, moderator warnings, and expiring posting mutes with audit logging.
- [x] Audit log for privileged and moderation actions (`moderation_logs`, visible in `/admin`).
- [x] Basic anti-spam controls: admin-configurable open/closed registration and new-account posting cooldown (`new_account_cooldown_mins`).

### Administration console

- [x] Expandable sidebar groups: Dashboard plus collapsible General settings, Security, Email & templates, Moderation, and System & backup groups whose sub-items deep-link to a concrete screen and highlight the active page.
- [x] Split every settings area into dedicated screens under `/admin/settings/{area}/{section}` (`general`, `security`, `email`, `moderation`, `system`) with one template partial per screen, a thin area shell, and always-open content cards instead of collapsed accordions.
- [x] Keep legacy console URLs compatible: `/admin/settings` and `/admin/settings/{group}` redirect to the nested general screens, while `/admin/security`, `/admin/email`, `/admin/moderation`, and `/admin/system` still render their first section.
- [x] Point post-save redirects, dashboard shortcuts, and moderator navigation at the matching settings screen so operators land on the screen they acted on.

### Daily forum use

- [x] Multi-tag thread composer with chip suggestions (up to three), clickable tag filters, and `/tags?tag=...` results. Evidence: `src/web/actions.rs` (`parse_thread_tags`, `create_thread_action`), `src/db/threads.rs`, `templates/forum/new_thread.html`, `static/js/prefix_tags.js`, and `thread_creation_accepts_multiple_tags_and_filters_by_any_tag`.
- [x] Real `/tags` index with alphabetical grouping, per-tag colors/descriptions, recent threads, and tag-filter pages. Evidence: `src/web/forum.rs` (`tags_index_page`, `tag_page`), `templates/forum/tags.html`, and `thread_creation_accepts_multiple_tags_and_filters_by_any_tag`.
- [x] Admin **Tags** manager with create, rename, delete, description, color, and compact inline row editing. Evidence: `src/web/admin/tags.rs`, `src/db/tags.rs`, `templates/admin/tags.html`, `static/js/admin.js`, `static/css/admin.css`, migrations `v20`/`v21`.
- [x] Moderator/admin official thread-prefix assignment from the moderation menu, with permission checks, audit logging, and clear/apply support. Evidence: `src/web/routes.rs` (`/threads/{id}/prefix`), `src/web/actions.rs` (`set_thread_prefix_action`), `src/db/moderation.rs` (`set_thread_prefix`), `src/web/forum.rs` (`prefix_options`), and `moderators_assign_thread_prefixes_and_members_cannot`.
- [x] Pagination for thread lists and long discussions (`25` threads/page, `20` posts/page).
- [x] Direct links to posts (`/posts/{id}`) and automatic page-aware jump to a requested post.
- [x] Per-user toggleable post reactions (`Like`, `Love`, `Haha`, `Wow`, `Helpful`) with vector SVG icons and schema `v7` tracking (`post_user_reactions`).
- [x] Persistent post bookmarks (`/bookmarks`, HTMX toggle on posts), thread following (`/followed`), per-thread reply drafts, and per-user unread tracking with per-thread and mark-all-read actions. Mark all read uses an authenticated CSRF-protected `POST`; read-only notification links do not mutate state.
- [x] Reject reply drafts on locked threads; check thread lock/reply permissions before existing-thread attachment uploads while preserving category permission checks for new-thread uploads.
- [x] Rate-limit image uploads and apply mute and verified-email requirements at the upload endpoint.
- [x] Configurable outgoing email delivery (SMTP with provider presets + Resend, Postmark, Mailgun, SendGrid, Brevo, and MailerSend APIs), customizable HTML/plaintext email templates with live preview, and delivery logs in `/admin/settings/email` (provider, test, templates, and logs screens).
- [x] Subpath deployment (`NEOFORUM_BASE_PATH`), canonical URLs for homepage/latest feeds, forum directories, categories, and pagination, legacy `/d/{id}` permanent redirects, and public `/sitemap.xml` discovery.
- [x] Add a `WebSite` JSON-LD block to the homepage with the configured forum name, canonical URL, and search action.
- [x] Personal notification center wired to the header bell icon (`@username` mentions, post quotes, replies, reactions, and an unread badge counter).
- [x] Optional email notifications for followed-thread replies (admin-toggleable in `/admin/settings/email/provider` with customizable template, per-member opt-in/out in Account settings, one-email-until-visit throttling, async delivery, and RFC 8058 one-click unsubscribe).
- [x] Quick Reply formatting toolbar (bold, italic, code blocks, links, and live Markdown preview).
- [x] Quick Reply drag-and-drop image attachments (validated PNG/JPEG/WebP uploads inserted as Markdown).
- [x] Schema.org `DiscussionForumPosting` JSON-LD structured data on thread pages (author, timestamps, reply count, and interaction stats) for rich search snippets.
- [x] Separate site, category, and profile navigation. The avatar/name opens the member profile directly; account shortcuts use a `Forums → Members → member → section` path, and Mark all read sits beside category links for signed-in users. The redundant My posts shortcut is omitted because the profile already contains the posts section.
- [x] Hide unavailable guest post actions and avoid rendering an empty post footer; remove the post-footer divider line and clean up the site footer separator.
- [x] HTMX Quick Reply polish: smooth `scrollIntoView` and brief highlight pulse on newly appended replies.
- [x] Responsive mobile layout, keyboard focus styling, reduced-motion support, and usable empty/error states.
- [ ] Add more forum-wide locales.
- [x] Display timestamps in each reader's local timezone.
- [x] Clear list views for latest, new, unanswered, popular, and followed content.
- [x] Generate dynamic per-thread meta descriptions from the opening post (HTML-stripped, ~155 characters) and streamline thread page titles to `Thread Title | Site Name`.
- [x] Add Open Graph (`og:*`) and Twitter/X Card meta tags on thread, forum, and homepage pages for social previews.
- [x] Expand thread JSON-LD structured data with opening-post `text`, `dateModified`, multi-image support, quote/filename-alt cleanup, and visible `comment` entries (including reaction counts) on `DiscussionForumPosting`, automatic `QAPage` schema for solved threads with accepted answers, `ProfilePage` JSON-LD for active public profiles, and `BreadcrumbList` schema on thread, forum, and profile pages.
- [x] Provide built-in `/robots.txt`, `/rss.xml`, per-forum `/forums/{slug}.{id}/rss.xml` (with `<link rel="alternate">` discovery), and subpath-aware `/sitemap.xml` with UTC ISO-8601 `lastmod` timestamps.
- [x] Apply `rel="ugc"` only to external links (omitting it on relative and same-origin internal links) and add `rel="nofollow"` to sort/filter query URLs (such as `?view=reaction_score`).
- [x] Emit real pixel `width`/`height` dimensions for local uploaded images (with safe fallback dimensions when unavailable), promote the opening post's first image with `fetchpriority="high"` for LCP, keep subsequent images `loading="lazy"`, and include explicit dimensions on avatars and logos to prevent layout shift (CLS).

## Phase 2 — Production readiness and migration

### Installation and operations

- [x] First-run setup for the initial administrator and basic forum identity settings (name and logo URL).
- [x] Production configuration for bind address, database path, uploads directory, base path, HTTPS cookies, trusted proxy, optional challenge service, and email.
- [ ] Add a separate data-directory setting only if deployments need the database and uploads in distinct configurable locations; uploads already default beside the database.
- [x] Start fresh installations without seeded demo users, categories, or discussions; no separate seed-mode switch is needed.
- [x] CLI commands for backup, restore, and diagnostics (`neo_forum backup`, `neo_forum restore`, `neo_forum doctor`).
- [x] Linux service/deployment guide, reverse proxy guide, logging, and health check (`docs/DEPLOYMENT.md`, `/healthz`).
- [x] Versioned database schema tracking (`schema_migrations`) and idempotent migrations.
- [x] Upgrade and rollback guidance; `restore` creates an automatic pre-restore backup (`docs/DEPLOYMENT.md`).
- [x] Add migration fixtures for schema v16 to v17 and recovery of missing v17 columns when the migration marker already exists.
- [x] Add the forward-only v17 to v18 migration for forum-scoped moderator assignments, v18 to v19 for multi-tag thread storage, v19 to v20/v21 for tag metadata and colors, v21 to v22 for case-insensitive unique usernames (`idx_users_username_nocase`), and v22 to v23 for solved threads (`threads.accepted_post_id`).
- [x] Verified online database backup and restore (`VACUUM INTO` + `PRAGMA integrity_check`) plus coordinated `.tar.gz` full-archive backup and restore bundling both SQLite and the persistent `uploads/` directory (CLI + Admin System & Backup download).
- [x] Document SQLite/WAL operational characteristics and single-server deployment limits (`docs/DEPLOYMENT.md`).
- [x] Verify restore procedures on a clean installation (automated disk round-trip test in `src/ops.rs`).
- [x] Batch high-frequency SQLite writes (such as thread view counters and non-critical activity updates) in memory and flush them periodically in a single WAL transaction, including a flush on graceful shutdown, to prevent write-lock contention under higher traffic.
- [x] Keep SQLite WAL as the documented zero-dependency, single-server backend. A PostgreSQL/Redis storage abstraction is deferred until measured scale or a concrete deployment requires it.

### Community import adapters (post-1.0; source platform not selected)

No importer is included in 1.0. Each adapter needs a named source platform, field mapping, media rules, and source-specific test fixtures. Reopen this work only when an actual migration target is chosen.

## Phase 3 — Stable 1.0 release contract and operations

### Stable platform and release contract

- [x] Keep the 1.0 baseline at SQLite schema v17 and ship forward-only v18 `forum_moderators`, v19 `thread_tags`, v20 `tag_metadata`, v21 metadata-color, v22 `idx_users_username_nocase`, and v23 `threads.accepted_post_id` migrations.
- [x] Define compatibility guarantees and supported upgrade paths in `docs/DEPLOYMENT.md`.
- [x] Configure tagged Linux and Docker release artifacts with checksums, version metadata, and checks against reusing existing version tags.
- [x] Add the project changelog.
- [x] Publish the `v1.0.0` release notes in `CHANGELOG.md` and GitHub Releases.
- [x] Add contribution guidance and issue templates.
- [x] Document the current supported-version and security-update policies in `docs/SECURITY.md`.

### Integration API and extension runtime (deferred until there is a real consumer)

- [ ] Define a versioned extension manifest: ID, version, compatibility, dependencies, and declared capabilities.
- [ ] Provide documented extension points for routes, events, pages, menus, settings, permissions, and commands.
- [ ] Namespace extension routes, settings, database objects, and logs.
- [ ] Provide versioned extension migrations and clear enable/disable/uninstall behavior.
- [ ] Support dependency and compatibility checks before activation or update.
- [ ] Provide an example extension and a developer guide.
- [ ] Specify extension failure reporting and recovery behavior.
- [ ] Treat extensions as trusted code at first; clearly explain that installed code can affect the forum process and data.
- [ ] Do not enable one-click installation of arbitrary packages until package provenance, integrity, permissions, and recovery are designed.
- [ ] Prioritize an embedded WASM runtime (such as Wasmtime) as the primary sandboxed extension host to keep single-binary deployment intact and isolate extension crashes from the core process; reserve separate-process IPC only for extensions that genuinely need out-of-process execution.

## Phase 4 — Community import adapters, extensions, and ecosystem

Start an importer only after choosing a source platform. Start an API or extension runtime only after naming a real consumer and documenting its use case. Neither is required to ship the 1.0 core forum.

- [ ] Start with a community-maintained extension catalog containing source, publisher, version, compatibility, and install instructions.
- [ ] Define extension review and reporting processes; do not imply that catalog listing guarantees safety.
- [ ] Add extension installation/update UI only after compatibility and integrity checks are in place.
- [ ] Consider package signing/checksums and verified publisher identity.
- [ ] Encourage optional features to live outside core when they are not required for secure forum operation.

Potential extensions:

- [ ] SSO/OAuth identity providers.
- [ ] Rich editor, mentions, emoji, and additional embed providers.
- [ ] Polls, badges, reputation, and other community-specific gamification.
- [ ] Wiki/knowledge base and blog features.
- [ ] Custom profile fields.
- [ ] Alternative search providers and advanced search.
- [ ] SEO controls, structured data, and sitemap options.
- [ ] S3-compatible media storage, CDN integration, and image processing.
- [ ] Webhooks, bots, and Discord/Matrix integrations.
- [ ] Themes and presentation packages.
- [ ] Membership/payment integrations where a community needs them.

## Deferred core work (post-1.0)

### Per-action moderation permissions

Forum-scoped moderator assignments answer “which forums?”. Per-action permissions answer the next question: “which moderation actions?”. Keep this deferred until a real community needs narrower delegation; when it does, a compact checklist with optional presets is preferable to an overwhelming matrix.

Example: assign Ali to a forum but tick only **view reports**, **resolve reports**, and **hide posts**. Ali then cannot delete threads, pin/lock, edit posts, or restore trash there.

- [ ] Define a compact action set: view reports, resolve/dismiss reports, hide/restore posts, edit posts, delete posts, pin/lock/move/delete threads, and restore trash items.
- [ ] Let admins tick individual actions per member and forum under Members & Roles, with optional presets such as **Report handler**, **Content moderator**, **Thread moderator**, and **Full moderator**.
- [ ] Store per-action grants separately from forum scope and keep global moderators/administrators as all-action actors.
- [ ] Enforce the grants in report, trash, thread, and post handlers, including cross-forum and cross-action denial.
- [ ] Audit permission changes and add HTTP lifecycle coverage for allowed and denied actions.
- [ ] Keep the UI legible: show the effective action summary for each member/forum and avoid exposing actions that the role cannot use.

## Phase 5 — Official NeoForum community

- [ ] Launch the official NeoForum support forum when account security, permissions, moderation, backups, and upgrades are ready for real users.
- [ ] Use it to support installations, collect feedback, publish release notes, and coordinate contributions.
- [ ] Run NeoForum itself on NeoForum and document the deployment and operational lessons.
- [ ] Keep the official community useful as a live reference installation without making it the only support channel.

## Core-versus-extension boundary

Core responsibilities:

- Accounts, sessions, authorization, groups, and permissions.
- Categories, discussions, posts, canonical URLs, and essential navigation.
- Safe content rendering, moderation primitives, and auditability.
- Configuration, migrations, backups/restores, and upgrade safety.
- A stable API and extension contract may be added later when a concrete integration requires it.

Good extension candidates:

- Optional integrations, themes, specialized content types, alternative providers, and community-specific workflows.

## Stable 1.0 release checklist

- [x] Exercise a fresh install and administrator setup through the HTTP lifecycle tests.
- [x] Exercise account, permission, moderation, and recovery paths through the HTTP and database test suites.
- [x] Exercise SQLite and full backup/restore, including uploaded files, through tests and the local Docker CLI.
- [x] Exercise the supported schema v16 to v23 upgrade path and document rollback using a full pre-upgrade backup.
- [x] Log unexpected database and template failures while returning generic user-facing errors; keep secret values out of responses.
- [x] Maintain the ASVS 5.0.0 review as an internal checklist, record open and deployment-only evidence, and make no certification claim.
- [x] Document the v1.0 compatibility boundary, supported versions, and upgrade path.

The ASVS tracker continues to list controls that need separate browser or deployment evidence. Local release checks do not verify the live reverse proxy, mail provider, or production host.

## Implementation snapshot — 2026-12-16

Checklist status: **106 done / 38 open / 144 total**. The remaining open items are intentionally post-1.0 or conditional: additional locales beyond English/Turkish, an optional separate data-directory setting, the extension manifest/runtime/catalog, per-action moderation grants, and the official NeoForum community.

### Verified v1.0.7–v1.0.10 work

| Area | Code evidence | Verification |
| --- | --- | --- |
| v1.0.7 security & concurrency hardening | `src/web/install.rs`, `src/security.rs`, `src/db/migrations.rs` (v22 `idx_users_username_nocase`), `src/web/actions.rs`, `src/web/account.rs`, `src/web/auth.rs`, `src/ops.rs`, `templates/admin/layout.html` | `post_install_endpoint_is_blocked_and_does_not_write_uploads`, `registration_enforces_case_insensitive_ascii_usernames`, `csp_nonce_does_not_leak_into_user_markdown_and_admin_has_no_inline_script`, `unsubscribe_token_does_not_leak_private_or_deleted_thread_titles`, `hidden_posts_muted_edits_and_private_moved_threads_are_blocked`, `fts5_search_handles_uppercase_boolean_operators_without_500`, `preview_body_requires_auth_csrf_and_supports_long_post_bodies`, `account_security_rate_limits_and_root_delete_clears_cookie_and_drafts`, `subpath_root_healthz_htmx_polling_and_mention_word_boundaries_work`, `client_ip_prefers_real_ip_and_rightmost_xff_only_when_proxy_trusted`, `uploaded_logo_reencodes_and_strips_trailing_metadata` |
| v1.0.8 solved threads (`QAPage`), RSS, `ProfilePage`, and LCP | `src/db/migrations.rs` (v23 `threads.accepted_post_id`), `src/db/threads.rs`, `src/web/forum.rs`, `src/web/actions.rs`, `src/markdown.rs`, `templates/forum/thread.html`, `templates/forum/profile.html` | `solved_threads_emit_qapage_schema_enforce_permissions_and_support_forum_rss`, `accepted_solution_toggle_and_auto_clear_on_hide_or_delete`, `enhance_post_images_resolves_real_dimensions_and_promotes_first_image`, `schema_plain_text_strips_quoted_blocks_and_filename_alts`, `formats_sitemap_lastmod_as_utc_iso8601` |
| v1.0.9 Guides prefix, aligned header pills, and single-line tags | `static/css/forum.css`, `static/js/prefix_tags.js`, `templates/forum/thread.html`, `templates/forum/trending.html`, `templates/forum/category.html`, `templates/forum/new_thread.html`, `templates/partials/thread_row.html` | Full regression suite + `node --check` on all custom `static/js/*.js` scripts |
| v1.0.10 mail log retention, `V14.2.1` closure, and ASVS tests | `src/mail/mod.rs`, `src/db/mail.rs`, `src/main.rs`, `src/web/admin/email.rs`, `src/web/auth.rs`, `templates/admin/settings/email/logs.html`, `static/css/admin.css` | `mail_log_retention_prunes_expired_entries_and_manual_clear_audits`, `admin_mail_log_retention_and_clear_enforce_auth_and_prune_expired_logs`, `authentication_tokens_stay_out_of_paths_and_get_is_read_only`, `password_policy_accepts_64_and_128_byte_passphrases_without_character_rules`, `passwords_are_stored_unmodified_with_argon2id_default_parameters` |
| Schema v16–v23 upgrade path | `src/db/migrations.rs`, `src/db/tests.rs` | `upgrades_schema_v16_to_current_without_losing_users_or_thread_follows`, `repairs_a_missing_v17_column_even_when_the_migration_is_marked_applied` |
| Test suite & checks (`v1.0.10`) | — | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`: **75 unit + 26 HTTP lifecycle tests (101 total) passed**; `node --check` passed on all custom `static/js/*.js` files; `cargo audit --no-fetch`: 0 vulnerabilities, 6 allowed warnings |

Local verification does not include a production deploy, live reverse-proxy validation, or mail-provider delivery.

## Security references

- [OWASP Application Security Verification Standard (ASVS)](https://asvs.owasp.org/)
- [OWASP Authentication Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Authentication_Cheat_Sheet.html)
- [OWASP Session Management Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html)
- [OWASP File Upload Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/File_Upload_Cheat_Sheet.html)

This roadmap is based on the project direction and prototype status as of December 2026. Revisit priorities as real installations and contributor feedback reveal what communities need most.
