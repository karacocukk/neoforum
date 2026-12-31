# Changelog

NeoForum release notes are recorded here. Versioned releases are tagged `vMAJOR.MINOR.PATCH`; release assets include checksums.

## [1.0.11] - 2026-12-31

### Anti-Spam & Moderation

- **New-member external link approval queue (schema v24):** Threads, replies, and post edits from non-staff accounts with fewer than 2 approved posts that contain external links are automatically held in `pending_approval = 1`, hidden from public listings, search, RSS, sitemap, notifications, and counts until approved under **Admin → Moderation → Approval queue**.
- **Optional StopForumSpam signup check:** Added a fail-open 3-second signup check against the StopForumSpam API for registration IP and email, configurable under **Admin → Security → Anti-spam & Registration**.
- **One-click Spam Cleaner:** Added transactional spam cleanup (`POST /users/{id}/clean-spam` and `/admin/queue/{id}/clean-spam`) that bans the account, revokes active sessions, soft-deletes all threads and posts, removes pending queue items, recomputes counters and FTS5 index, and logs an audit entry.

### Security & Dependencies

- **Patched `RUSTSEC-2026-0716`:** Upgraded `ammonia` from `4.2.5` to `4.2.9` and refreshed yanked transitive crates (`pin-project-lite` `0.2.19`, `serde` `1.0.230`) so `cargo audit` reports zero vulnerabilities.
- **Rust 1.101 Clippy compatibility:** Moved the `#[cfg(test)] mod tests` block to the end of `src/models/admin.rs` to satisfy `clippy::items_after_test_module`.

### Admin UI Polish

- **Calmer, high-signal Admin console:** Replaced pastel bordered pills and geometric icons across the moderation log, dashboard KPIs, queues, trash, and member rows with restrained status dots and plain typography while preserving NeoForum's brand palette and sidebar geometry.
- **Compact member row actions:** Consolidated member row buttons into a floating **Actions** dropdown menu that stays unclipped inside tables and after live search updates, and shortened the Trash heading and navigation label.

## [1.0.10] - 2026-12-16

### Security & Operations

- **Configurable email delivery log retention & manual clear:** Added `mail_log_retention_days` (default `30` days, configurable under **Admin → Email & Templates → Recent Delivery Log** to `7`, `14`, `30`, or `90` days, or count-only latest 100 entries) with automatic pruning on write, startup, and hourly background maintenance, read-only filtering on `GET`, and a CSRF-protected manual clear action (`POST /admin/email/logs/retention`, `POST /admin/email/logs/clear`) with audit logging.
- **Closed OWASP ASVS `V14.2.1` (removed legacy path-style auth redirects):** Removed the transitional `GET /reset-password/{token}` and `GET /verify-email/{token}` redirect routes so auth tokens are accepted strictly via URL fragments and POST bodies, returning `404` without reflecting or consuming path tokens.
- **Expanded ASVS security test coverage & documentation:** Added automated unit and HTTP lifecycle tests verifying 64-byte and 128-byte passphrases without character-class rules (`V6.2.5`, `V6.2.9`), unmodified password storage without trimming or case folding (`V6.2.8`), Argon2id default parameters (`$argon2id$v=19$m=19456,t=2,p=1$`, `V11.4.2`), and mail log retention/clear authorization and pruning; updated `docs/SECURITY.md`, `docs/ASVS_REVIEW.md`, `docs/DEPLOYMENT.md`, and `docs/ROADMAP.md`.

### UI Polish

- **Cleaner Admin Email logs & sidebar:** Aligned the delivery log retention selector, **Save**, and **Clear logs** buttons onto one clean baseline with consistent full-height button styling, removed the redundant log count chip, and simplified the `Email Templates` / `E-posta Şablonları` navigation and section heading.

## [1.0.9] - 2026-12-15

### UI & UX Polish

- **Guides badge promoted to title prefix:** Moved the `Guides` (`is_wiki`) badge to the leading prefix position before thread titles across thread headers, trending lists, category listings, and partial thread rows, matching main prefix sizing, dark mode styling, and linking directly to `/guides`.
- **Consistent thread header pill alignment:** Aligned `Locked` and `Solved` pills inside thread headers to the exact height, font size, border radius, and baseline offset of large title prefixes.
- **Single-line scrolling Tags & cleaner Forums picker on Post Thread:** Prevented the Tags chip input from wrapping to a second row (fixed `44px` height with smooth horizontal auto-scroll), removed excess right-side padding on the Forums dropdown trigger, and balanced the Forums/Tags columns at `53% / 47%`.

## [1.0.8] - 2026-12-14

### Added

- **Solved threads & Accepted Answers (`QAPage` schema):** Thread authors (on unlocked threads) and moderators/admins can mark or unmark a reply as the accepted solution via `POST /posts/{id}/solution` (backed by schema v23 `threads.accepted_post_id`). Solved threads show a `Solved` badge in thread lists and headers, a `Jump to solution` button, an `Accepted solution` highlight card, a per-forum `?status=solved` filter, audit logging, automatic clearing when the accepted post is hidden/deleted/purged, and Google-compliant `QAPage` (`Question` + `acceptedAnswer` + `suggestedAnswer`) JSON-LD structured data.
- **Built-in `/robots.txt`, `/rss.xml`, and per-forum RSS (`/forums/{slug}.{id}/rss.xml`):** Added RSS 2.0 feeds with `atom:link`, `dc:creator`, RFC 2822 `pubDate`, strict guest-visibility enforcement, canonical slug redirects, and `<link rel="alternate" type="application/rss+xml">` auto-discovery on site and forum pages.
- **`ProfilePage` JSON-LD for active public member profiles:** Non-banned members with visible public activity receive `ProfilePage` (`mainEntity: Person`, `dateCreated`, `WriteAction`) and `BreadcrumbList` JSON-LD plus Open Graph profile metadata; empty, private-only, and banned profiles stay `noindex, follow`.

### Performance & SEO

- **Real local image dimensions & LCP optimization:** Local post attachments (`/i/{id}`, `/static/uploads/...`, `/assets/...`) now emit their real pixel `width` and `height` (via cached image header inspection) instead of hardcoded `640x360` fallbacks, preventing layout shifts (CLS) on portrait/square uploads. The opening post's first image is promoted with `fetchpriority="high"` (eager loading) for faster LCP while remaining images stay `loading="lazy"`.
- **Cleaner structured data & HTML semantics:** Strip filename-like image `alt` strings (such as `Ekran Resmi ....png`) from plain text, meta descriptions, RSS summaries, and JSON-LD `text`; omit quoted `<blockquote>` blocks from JSON-LD `text` and image extraction; support multi-image arrays in `DiscussionForumPosting`/`Comment` schema; add explicit `width`/`height` attributes to logo and avatar images; replace hidden mobile drawer `<h2>` labels with `<p>` elements for a cleaner `H1 → H2` document outline; capitalize the `Messages` label in post author metadata.
- **Subpath-consistent `/sitemap.xml`:** Use `seo_public_base_url` consistently when `site_base_url` omits `NEOFORUM_BASE_PATH`, emit full UTC ISO-8601 `lastmod` timestamps, and remove deprecated `<changefreq>` and `<priority>` elements.

## [1.0.7] - 2026-12-13

### Security

- Block `POST /install` immediately once an administrator exists (returning `404 Not Found` before any form or logo upload processing) and make initial administrator creation atomic with `BEGIN IMMEDIATE`.
- Harden reverse-proxy client IP extraction to prefer `X-Real-IP` and fall back to the rightmost valid `IpAddr` in `X-Forwarded-For`, preventing client-spoofed rate-limit bypasses; store per-bucket windows and enforce a hard bucket cap in `RateLimiter`.
- Enforce case-insensitive unique usernames at the schema level (`idx_users_username_nocase`, schema v22) and unify registration, installation, and profile updates on ASCII-only username validation (3–32 characters) to prevent impersonation and homoglyphs.
- Replace global HTML placeholder substitution with explicit per-template CSP nonces for JSON-LD scripts so user Markdown can never leak or trigger a CSP nonce, and remove the inline `<script>` block from the admin layout.
- Enforce thread visibility and non-deleted checks on `/email/unsubscribe` token lookups so private or trashed thread titles are never disclosed.
- Filter hidden posts (`is_hidden = 1`) and inaccessible categories consistently across profiles, hover previews, FTS5 search, bookmarks, notifications, and `/account/export`; refresh FTS immediately when hiding or restoring a post; block muted users from editing posts and authors from editing/deleting hidden or moved-to-private posts.
- Convert `/preview-body` and `/threads/{id}/preview-body` to authenticated, CSRF-protected, rate-limited `POST` endpoints with `X-Robots-Tag: noindex, nofollow`.
- Add rate limiting to `/account/email`, `/account/password`, and `/account/delete`; re-encode uploaded logos, avatars, and attachments to strip EXIF/metadata; restrict temporary backup archive permissions to `0600` on Unix.

### Performance

- Move Argon2 password hashing and verification outside the global SQLite mutex and onto `tokio::task::spawn_blocking`, and verify a dummy Argon2 hash for unknown/banned login attempts to mitigate timing enumeration.
- Batch-load thread post reactions in a single query, release the SQLite mutex before Markdown plain-text extraction, and derive quote snippets without re-parsing Markdown twice per post.
- Eliminate N+1 category permission queries in `unread_thread_ids`, `list_notifications`, and `unread_notification_count`, batch `forum_extended_settings()` into a single `SELECT`, replace full-table `@mention` scans with exact word-boundary lookups, and configure `PRAGMA busy_timeout = 5000`.

### Fixed

- Fix SQLite FTS5 `500` errors on uppercase boolean tokens (`AND`, `OR`, `NOT`) by quoting search terms as FTS literals.
- Fix account deletion failing with `500` due to `NULL` writes on `NOT NULL` profile columns (`bio`, `location`, `website`, `avatar_url`), clear `email_unsub_token` and leftover user state rows (`user_drafts`, `forum_moderators`, `user_mutes`, read states), and use `state.cookie_path()` so root-mounted deployments clear session cookies properly.
- Fix Markdown external link `rel="ugc nofollow noopener noreferrer"` bypass via quoted attribute values and balance nested `<blockquote>` rendering.
- Fix live notification badge polling stopping after first load (`hx-swap="outerHTML"` → `innerHTML`) and deduplicate mobile/desktop polling into a single request.
- Fix long-post live preview `414 Request-URI Too Large` errors by submitting previews via `POST`, hide the post delete button for authors on locked threads, guard desktop share-link fallback labels, add delegated confirmation prompts to admin member actions, fix audit log pagination base URL and `"members"` filter, use configured homepage tagline in meta descriptions, and remove a duplicate shutdown flush block in `main.rs`.
- Expose `/healthz` at the root path even on subpath mounts (`NEOFORUM_BASE_PATH`), set `NEOFORUM_UPLOADS_DIR=/data/uploads` in `Dockerfile`, exclude local upload/asset directories in `.dockerignore`, and run verification checks on `workflow_dispatch` plus update `:latest` on versioned Docker releases.

## [1.0.6] - 2026-12-12

### Added

- Add moderator and admin thread-prefix assignment from the thread moderation menu. Official prefixes come from the tags managed under **Admin → Forums → Tags**; regular members can keep adding ordinary tags but cannot assign a prefix, and prefix changes are recorded in the audit log.
- Add a real `/tags` index that groups tags alphabetically, renders each tag header in its own tone or custom color, shows up to five recent threads per tag, and links to the full filtered list.
- Add a **Tags** manager under **Admin → Forums** with create, rename, delete, description, and header color controls. Tag descriptions appear on the tags index and tag filter pages.
- Add tag descriptions backed by a migration-managed metadata table, and surface them in the tags index, tag filter pages, and their meta descriptions.

### Changed

- Redesign the **Admin → Forums → Tags** content area as a compact single-line list with color badges, truncated descriptions, thread counts, and inline edit/delete actions. Editing opens beneath one row at a time; adding tags uses a compact panel opened from the page heading, with color-code entry and a live badge preview.

### Fixed

- Remove the tag/thread count summary from the `/tags` heading and show each tag's thread count before its description.

- Align the official prefix badge with the thread title line in the thread header.

- Highlight the active admin sidebar sub-item, keep Forums a collapsible group that opens on Forums/Tags pages and closes on other pages, make its parent row navigate to Forums while the caret toggles Tags, and align active card edges inside the sidebar width.

- Render read thread titles at normal weight and keep unread thread titles bold, based on the server-side read state instead of a client-only toggle.

## [1.0.5] - 2026-12-12

### Security

- Enforce the 80-megapixel attachment guard even when WebP conversion is disabled, so oversized images are rejected on default installations instead of only when admins enable conversion.

### Fixed

- Autolink bare `http(s)` URLs in post Markdown and the composer preview, and give content links a blue color that underlines on hover in both themes.
- Make the per-post share button open the native share sheet when available, fall back to a resilient clipboard copy, and show a visible copied state instead of failing silently.

### Documentation

- Add a "Deploy it" README section with minimum hardware guidance and ready-to-run deployment files: `docker-compose.yml`, `deploy/neoforum.service`, `deploy/Caddyfile.example`, and `deploy/nginx.conf.example`.
- Add a `docs/README.md` documentation index, align the deployment guide with the shipped files, and record the 1.0.4 and 1.0.5 ASVS preflights in the review log.

## [1.0.4] - 2026-12-11

### Forum navigation and category pages

- Give category pages a dedicated layout: the category title and description are followed by one section per child forum, each with its own description and up to eight recent threads. Category pages no longer render the feed tab strip or the separate sub-forums table.
- Hide the global feed tab strip on individual forum pages while keeping the `/forums` index and the Latest, New posts, Unanswered, Popular, Guides, and Followed feeds unchanged.
- Keep the `/forums` directory on its group-based layout, separate from the category page template.

### Tags and thread creation

- Keep composer-added tags in the thread meta row instead of automatically promoting the first tag to the title prefix. Legacy or moderator-assigned prefixes still render before the title.
- Update the composer label to **Tags** / **Etiketler** to match the multi-tag editor.

## [1.0.3] - 2026-12-11

### Moderation

- Add forum-scoped moderator assignments through **Members & Roles**: each member can be given moderation access to selected forums, backed by the new schema v18 `forum_moderators` table. Global moderators and administrators keep all-forum access; scoped moderators only see assigned-forum reports and Staff Trash items, and moderation actions outside their scope are rejected. Scope changes revoke the member's sessions and are recorded in the audit log.
- Replace the separate global-moderator toggle with a single moderator-access editor: the member action now opens the forum scope screen, and a **Global moderator** option selects every forum and clears per-forum selections.

### Interface and responsive layout

- Keep the mobile "Post thread" action at its content width and on the same row as the page title, even on the narrowest phones.
- Close the other admin sidebar groups when one opens, so only a single settings section stays expanded.
- Replace the wrapping profile and account navigation with the same horizontal scroller used by the emoji picker: a shared `account_nav.html` partial across profile, settings, security, bookmarks, followed, and notifications pages; edge arrows that appear only when the strip overflows; a hidden scrollbar; smooth 60%-of-viewport steps; and the sign-out action at the end of the strip.
- Make the Members & Roles search live: typing debounces for 220 ms, refreshes the table and result count without a page reload, preserves the active role filter, and keeps the URL shareable. The search input and **Search** button now share a 38 px height, and the toolbar wraps cleanly on narrow screens instead of overflowing with the member table.
- Localize role pills in **Members & Roles** and forum profiles from the active interface language, so Turkish shows **Yönetici / Moderatör / Üye** while English keeps **Administrator / Moderator / Member**.
- Preserve the active forum when starting a thread from an empty category, so the new-thread form preselects that forum instead of falling back to the first available forum.
- Replace the flat new-thread forum picker with a desktop hierarchical tree: category headings stay in place, child forums are indented, branches expand in place, and the selected value shows its full path. The native select remains as the no-JS and mobile fallback while the mobile picker is planned separately.
- Turn the thread tag field into a multi-tag chip editor: **Enter** or a suggestion adds a gray chip (up to three), repeated tags are ignored, and existing tags appear as live suggestions while typing. Add the schema v19 `thread_tags` table, backfill existing prefixes, render every tag on thread lists/detail pages, and let prefix filters match any tag. The native prefix field and datalist remain as the no-JS fallback.
- Make thread tags clickable: each tag opens `/tags?tag=...`, which lists every visible thread carrying that tag from every forum, with its own breadcrumb, pagination, and page title.
- Center the active profile or account tab after fonts settle, sliding it into place once on load and correcting instantly on resize, while honoring `prefers-reduced-motion`.

## [1.0.2] - 2026-12-11

### Forum and accounts

- Make post image uploads configurable from the admin settings: the per-file limit (KB, default 2048) drives both the editor check and the server-side cap, admins can re-encode PNG/JPEG attachments to lossy WebP (quality 82), and conversions downscale the longest edge to a configurable size (default 1920 px, `0` keeps the original). Images over 80 megapixels are rejected before decoding.
- Serve new attachments under short 10-character names (`a-xxxxxxxxxx.webp`) with a matching `/i/{id}` route, so the Markdown the editor inserts stays readable (`![](/i/8EBYuaiDOr)`); longer `/static/uploads/...` paths from earlier posts keep working.
- Extract the rich editor into the shared `partials/reply_composer.html` component and reuse it in the reply box, the new-thread form and the edit-post form, with drafts staying reply-only and attachment uploads falling back to the selected category on the compose screen.
- Rebuild the editor toolbar on the self-hosted Font Awesome solid set, keep the caret on formatted text, and clear the upload status after a successful insert.
- Hide redundant feed tabs and filter menus on the Followed page, and redirect signed-in members away from the login and registration forms.

### Administration

- Split the admin settings into dedicated screens under `/admin/settings/{area}/{section}` (`general`, `security`, `email`, `moderation`, `system`) with one template partial per screen and thin area shells.
- Add expandable sidebar groups that deep-link to each settings screen and highlight the active page, and render settings cards always open.
- Keep legacy console URLs compatible: `/admin/settings` and `/admin/settings/{group}` redirect to the nested general screens, while `/admin/security`, `/admin/email`, `/admin/moderation`, and `/admin/system` render their first section.
- Point post-save redirects, dashboard shortcuts, and moderator navigation at the matching settings screen, and hide the audit screen from moderators without admin rights.

### Interface and responsive layout

- Normalise button and form-action geometry across the forum and admin console, give mobile form actions equal halves, and run mobile compose forms full-bleed.
- Self-host Roboto, polish the mobile composer toolbar and overflow behaviour, and keep thread status pills ahead of the mark-read action in feed rows.

### Documentation

- Restructure the README around the reader path with a centered header, focused badges, screenshots, and a shorter project overview.
- Document the per-screen admin settings map, configurable uploads, WebP conversion, short attachment links, and the shared composer in `docs/`.

## [1.0.1] - 2026-12-10

### Security

- Update `lettre` to 0.11.26 to address five RustSec advisories affecting SMTP message construction, header validation, and file transport handling.

## [1.0.0] - 2026-12-10

First stable release of NeoForum's self-hosted core forum.

### Forum and accounts

- Add the first-run English/Turkish installer and administrator-managed forum, category, and sub-forum setup.
- Provide member registration, profiles, account security, password reset, email verification, data export, and account deletion.
- Add discussion feeds, full-text search, replies, reactions, bookmarks, thread follows, notifications, and image attachments.
- Add administrator and moderator roles, granular forum permissions, reports, moderation actions, recoverable deleted content, and audit history.
- Support configurable SMTP and email API providers with editable templates and delivery logs.

### Security

- Store passwords with Argon2id and reject common or context-specific passwords.
- Use expiring, single-use, hashed authentication tokens; server-managed sessions; CSRF protection; rate limits; sanitized Markdown; and security headers.
- Keep authentication tokens out of request paths for new reset and verification links.

### Operations and compatibility

- Provide `backup`, `restore`, and `doctor` commands, including verified SQLite backups and full archives containing uploads.
- Publish Linux x86_64 binaries with SHA-256 checksums and versioned Docker images through GitHub releases.
- Set SQLite schema `v17` as the 1.0 baseline. The supported pre-1.0 upgrade boundary is documented in `docs/DEPLOYMENT.md`; the `v16` to `v17` migration is tested to preserve users and thread follows.
- Define the stable 1.x data and upgrade policy in `docs/DEPLOYMENT.md` and supported-version policy in `docs/SECURITY.md`.

### Scope

- Defer source-specific importers until a platform is selected and extension infrastructure until there is a concrete integration consumer.
