# NeoForum

NeoForum is a free, self-hosted forum engine written in Rust. It brings the dense, scannable layout of classic technology forums to a single lightweight server-rendered binary backed by SQLite, with a first-run installer, built-in moderation, online backups, and zero frontend JavaScript build pipeline.

> **Live in production:** NeoForum is now running live at **[getneotiler.com/social](https://getneotiler.com/social)** (mounted under a `/social` subpath) and is actively developed in the open on our real community. If you want to test it out, report bugs, share ideas, or contribute, feel free to [create an account](https://getneotiler.com/social/register) and join us there.
>
> **Project status: stable `v1.0.1`.** NeoForum includes accounts, profiles, JSON data export & account deletion, avatar & logo uploads, a hierarchical category/forum node tree with per-node access permissions, an 8-section admin console, a multi-provider email & HTML template studio (with followed-thread reply notifications and RFC 8058 one-click unsubscribe), password recovery, email verification, moderation with recoverable soft delete and a Staff Trash console, pagination, per-user toggleable SVG reactions, bookmarks, thread following, guarded post image attachments with admin-configurable limits, optional WebP conversion and short links, personal notifications, a rich editor shared across replies, new threads and edits, self-hosted HTMX, forum SEO structured data, a localized 404 page, subpath mounting (`NEOFORUM_BASE_PATH`), `/sitemap.xml`, security hardening, and verified SQLite + uploads `.tar.gz` backup/restore tooling. Platform-specific importers and an extension API remain deferred until a source platform or integration consumer is selected. Contributions and feedback are welcome.

## What works today

### Forum, editor & daily navigation

- **Discussions, feeds & filtering:** Thread creation, HTMX replies (self-hosted HTMX 2.0.4 with zero third-party script CDNs), post editing (with `edited_at` markers and FTS5 sync), pagination (`25` threads/page, `20` posts/page), and direct page-aware post permalinks (`/posts/{id}`). Includes Latest, New posts, Unanswered, Popular, Followed, and Guides feeds, semantic color-tinted thread prefix pills, per-forum sorting (`latest`, `newest`, `replies`, `views`, `reactions`), prefix and status filters (`Unanswered`, `Guides`), FTS5 search, reaction-based reply sorting, and personal notifications (`@mentions`, quotes, replies, reactions). Mark-all-read is an authenticated CSRF-protected `POST` action beside category links; notification read links remain read-only. The Followed page hides redundant feed tabs and filter menus. Long quotes collapse with a centered, localized “Show more” control.
- **Reactions & bookmarks:** Per-user toggleable reactions (`Like`, `Love`, `Haha`, `Wow`, `Helpful`) with bundled vector SVG icons and persistent post bookmarks (`/bookmarks`). On touch devices, tapping `Like` opens the reaction picker directly above the button and clamps cleanly inside the viewport.
- **Rich reply editor & image attachments:** The reply box, new-thread form, and edit-post form share the same editor experience: auto-growing Markdown input, a formatting toolbar, a mobile-friendly overflow menu, a searchable categorized emoji picker, protected quote cards, and distinct reply and multi-quote actions. Drafts are kept for replies, while compose-screen uploads attach to the selected forum. Admins choose the per-file upload limit; optional WebP conversion and automatic downscaling keep large photos fast to upload and display, and excessively large images are rejected. Uploads are shared through short links, and existing posts keep their previous image URLs. Uploads respect rate limits, posting mutes, email-verification rules, and per-forum create/reply permissions; locked threads reject drafts and attachments, and the upload status clears itself after a successful insert.
- **Hierarchical node tree & granular permissions:** Organize communities with **Categories** (section headers), **Forums**, nested **Sub-forums**, and **Link forums**, with sibling display ordering, visibility/read-only toggles, cycle protection, safe thread-migration deletion, and per-node **View** (`everyone`, `members`, `staff`, `admin`), **Create thread**, and **Reply** (`members`, `staff`, `admin`, `locked`) rules enforced server-side across feeds, search, profiles, and direct routes with cascading parent-category visibility.

### Accounts, security & moderation

- **Accounts, recovery, verification & security center:** Argon2 password hashing with common-password scoring, show/hide password toggles with live strength and match feedback, server-side expiring sessions, self-service password reset (`/forgot-password`, `/reset-password` with single-use SHA-256 hashed tokens carried in URL fragments and submitted in POST bodies, plus automatic session revocation), email verification (`/verify-email` with an explicit confirmation POST, site-wide unverified banner, optional verified-email posting requirement, and welcome emails), unified member profiles (`/u/{username}`) with custom PNG/JPEG/WebP avatar uploads, bio, location, HTTPS website, and inline forum signatures, JSON user-data export (`/account/export`), and a unified `/account/security` page for verified email/password changes, revoking other device sessions, and password-confirmed account deletion/anonymization (protecting the last admin). Signed-in members are redirected away from the login and registration forms.
- **Integrated account access & Turnstile:** Login and registration use forum-aligned responsive forms and optionally enable Cloudflare Turnstile from `/admin/settings/security/turnstile` or environment variables. Challenges are verified server-side; fresh installs remain challenge-free until both keys are configured.
- **Roles, moderation & Staff Trash:** Centralized server-side `Actor` permissions (`src/permissions.rs`) for administrators, moderators, members, and guests. Guests do not see Report, reactions, Bookmark, Quote, or Reply controls; Quote/Reply also stay hidden whenever the viewer cannot reply. Moderators and admins can pin, lock, edit, move, and soft-delete threads or replies, hide/restore posts, issue member warnings and expiring posting mutes, ban/unban accounts with immediate session revocation, review and resolve member reports, and restore soft-deleted items from the **Staff Trash** console in `/admin/settings/moderation/trash`, all recorded in `moderation_logs`. Permanent purge from Trash is restricted to administrators with audit logging, and soft-deleted content is filtered out across feeds, search, profiles, sitemaps, and counters. Moderators can use the moderation console without access to unrelated admin settings. Non-moderators cannot react to, report, or bookmark hidden posts. Members can edit and soft-delete their own replies (except on locked threads); they cannot delete an entire thread, and the first post is protected from individual deletion.

### Admin, email & operations

- **First-run setup & 8-section admin console:** `/install` detects browser language (`EN` / `TR`), uploads a custom logo, checks live password strength, and creates the initial administrator with zero seeded demo clutter. From `/admin`, administrators get an overview dashboard, general & policy settings under `/admin/settings/general/*` (tagline, open/closed registrations, new-account cooldown, image upload limits with optional WebP conversion and automatic downscaling, site-wide announcement banner, logo URL/upload, Google Analytics ID, configurable site/feed navigation & custom links, and optional mobile-drawer social links), a dedicated **Security** center (live posture overview at `/admin/settings/security/overview` plus Cloudflare Turnstile keys at `/admin/settings/security/turnstile`), an outgoing **Email & Templates** studio (`/admin/settings/email/*`), a hierarchical **Forums** node tree, **Members** search/filtering/roles/warnings/mutes/bans/session revocation, a **Moderation** console (`/admin/settings/moderation/{reports,trash,audit}`), and **System & Backup** screens (`/admin/settings/system/diagnostics` and `/ops`) with live uploads stats plus 1-click verified `.db` and full `.tar.gz` (SQLite + `uploads/`) backup downloads. Drawer links support Website, X, Facebook, LinkedIn, YouTube, GitHub, and Discord; blank entries are omitted and saved URLs are restricted to HTTP or HTTPS. Logo previews resolve correctly under subpath mounts.
- **Multi-provider email, template studio & followed-thread alerts (`/admin/settings/email/provider`):** Configure outgoing email with **SMTP** (STARTTLS / Implicit TLS / Plain plus 1-click presets for Amazon SES, Gmail, Zoho, Fastmail, Microsoft 365, Migadu, and Proton Mail) or native HTTPS APIs (**Resend**, **Postmark**, **Mailgun US/EU**, **SendGrid**, **Brevo**, **MailerSend**). API secrets are isolated per provider and never echoed back to the browser. Includes **5** editable HTML & plaintext templates (`password_reset`, `email_verification`, `welcome`, `followed_reply`, `test_email`) with clickable variable chips, a live sandboxed Desktop/Mobile preview, 1-click test delivery, and a delivery log. Optional followed-thread reply emails can be toggled by admins and per member in Account settings, throttle to at most one email per thread until the member visits again, deliver asynchronously in the background, and attach **RFC 8058** `List-Unsubscribe` / `List-Unsubscribe-Post` headers backed by a scanner-safe confirmation & one-click `/email/unsubscribe` endpoint.
- **Built-in operations CLI:** Single binary with `serve`, `backup` (WAL-safe `VACUUM INTO` + integrity verification, auto-selecting `.tar.gz` full archive with `uploads/` or `.db` SQLite-only), `restore` (path-traversal-safe `.tar.gz` or `.db` restore with automatic pre-restore rollback copy + integrity check), and `doctor` diagnostics (integrity, WAL mode, schema version, counts, and uploads directory stats), plus versioned `schema_migrations` (`v1` to `v17`), `GET /healthz`, and `Dockerfile`.

### Responsive UI, localization & SEO

- **Responsive layouts & mobile drawer:** Compact mobile layout (`<= 640px`) renders a single-row header with a full-height, theme-aware slide-over drawer (44px touch targets, grouped navigation, configured custom links, dynamic forum shortcuts, member actions, pinned brand header, and optional monochrome SVG social footer; brand shortens to “Social” below `360px`). Split-screen desktop and tablet ranges (`641px to 820px` and `821px to 1023px`) preserve scannable desktop-style thread rows, while full desktop (`>= 1024px`) retains the classic dense layout. Thread rows, menus, search suggestions, editor popovers, tables, and long URLs adapt cleanly across all widths. Buttons and form actions keep consistent sizing across screens, mobile form actions split evenly, and compose forms use the full width on small screens.
- **Localization, theming & Markdown:** English and Turkish interface copy (`locales/en.json` and `locales/tr.json`) is embedded at compile time. Includes sanitized server-rendered Markdown (`pulldown-cmark` + `ammonia`), modular CSS bundles with layered surface tokens, dark mode, and a wide layout toggle. Post action footers render only when the viewer has an available action, with no empty guest footer.
- **SEO & structured data:** `/sitemap.xml` discovery, page-preserving canonical slug redirects (`/threads/{slug}.{id}/`), `WebSite`, `DiscussionForumPosting` (with per-page `Comment` `@id`/`dateModified`/`url`), and `BreadcrumbList` JSON-LD, Open Graph & Twitter/X meta tags, `data-nosnippet` quote wrapping, pagination self-canonicals, localized borderless 404 page, and `noindex` directives for auth, account, admin, all member profiles, active forum filters, sorted views, and out-of-bounds pages.

## Quick start

You need a recent stable Rust toolchain.

```bash
git clone https://github.com/karacocukk/neoforum.git
cd neoforum
cargo run
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080). On the first launch, NeoForum redirects visitors to `/install` to choose the language, enter the forum name, and create the administrator account. Then open `/admin` to create forum sections before posting.

### Environment variables

By default, NeoForum binds to `127.0.0.1:8080` and creates `neo_forum.db` in the working directory:

| Variable | Default | Description |
| --- | --- | --- |
| `NEOFORUM_BIND` | `127.0.0.1:8080` | Socket address to listen on (use `0.0.0.0:8080` in containers) |
| `NEOFORUM_BASE_PATH` | *(unset)* | Optional URL subpath mount prefix (for example `/social` when hosted under `example.com/social`) |
| `NEOFORUM_DB` | `neo_forum.db` | Path to the SQLite database file |
| `NEOFORUM_UPLOADS_DIR` | Sibling `uploads/` directory beside `NEOFORUM_DB` | Optional persistent directory for logos, avatars, and post images |
| `NEOFORUM_COOKIE_SECURE` | *(unset)* | Set to `1` when serving over HTTPS to enable `Secure` cookies and HSTS |
| `NEOFORUM_TRUST_PROXY` | *(unset)* | Set to `1` only behind a trusted reverse proxy so rate limiting reads `X-Forwarded-For` / `X-Real-IP` |
| `NEOFORUM_TURNSTILE_SITE_KEY` | *(unset)* | Optional Cloudflare Turnstile site key fallback when the database setting is blank |
| `NEOFORUM_TURNSTILE_SECRET_KEY` | *(unset)* | Optional Cloudflare Turnstile secret fallback when the database setting is blank |
| `RUST_LOG` | `neo_forum=info` | Tracing log filter |

Uploaded files live in the persistent uploads directory. New post attachments are served through short, readable links; older posts keep their previous image URLs, and files from the legacy `static/uploads/` directory are copied into the persistent uploads directory at startup when needed.

### CLI commands

The same binary runs the server and handles SQLite operations:

```bash
neo_forum serve                    # Start the HTTP server (default)
neo_forum doctor                   # Verify SQLite integrity, WAL mode, schema version, counts, and uploads
neo_forum backup backup.tar.gz     # Create a verified full archive (SQLite snapshot + uploads/)
neo_forum backup backup.db         # Take an online, WAL-safe, integrity-verified SQLite-only backup
neo_forum restore backup.tar.gz    # Verify and restore DB + uploads (saves a rollback copy first)
neo_forum restore backup.db        # Verify and restore a SQLite-only backup (saves a .bak rollback copy first)
```

A lightweight `GET /healthz` endpoint returns `200 OK` (`ok`) for container and reverse-proxy health checks. See [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for Linux `systemd`, Caddy/Nginx HTTPS, Docker Compose, and upgrade/rollback guides.

### Running with Docker

```bash
docker build -t neoforum .
docker run --rm -p 8080:8080 -v neoforum_data:/data neoforum
```

## Security and current limitations

Passwords are hashed with Argon2id; user-set passwords are 12 to 128 UTF-8 bytes and must pass common-password scoring. Sessions are stored server-side, use 64-character random tokens, expire after 1 or 14 days, rotate on sign-in, and are revoked on logout, account deletion, password reset, bans, or privilege changes. Cookies use `HttpOnly` and purpose-specific `SameSite`; with `NEOFORUM_COOKIE_SECURE=1` they also use `Secure` and the `__Secure-` prefix, and HSTS is enabled. All state-changing forms, including `/install`, `/login`, `/register`, posting, editing, bookmarks, reports, reactions, and moderation actions, enforce constant-time CSRF verification. Responses include `Content-Security-Policy`, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`, and `Permissions-Policy`, backed by a 64 KB global body cap and per-IP sliding-window rate limits. See [docs/SECURITY.md](docs/SECURITY.md) for the security policy and vulnerability reporting process.

NeoForum 1.0 is the stable core forum and operator-workflow release. Importers and API/extension infrastructure remain out of scope until a concrete source or integration consumer is selected. [docs/ASVS_REVIEW.md](docs/ASVS_REVIEW.md) tracks applicable OWASP ASVS 5.0.0 requirements; it is an engineering checklist, not a certification or independent penetration test. Track product and engineering work in [docs/ROADMAP.md](docs/ROADMAP.md).

## Screenshots

![Latest discussions](https://raw.githubusercontent.com/karacocukk/neoforum/3e4799e73668c956c3616ec493c11ef53180fe65/docs/trending.png)

![Discussion thread](https://raw.githubusercontent.com/karacocukk/neoforum/3e4799e73668c956c3616ec493c11ef53180fe65/docs/thread.png)

## Technology

| Area | Technology |
| --- | --- |
| HTTP server | Axum, Tokio, Tower HTTP |
| HTML rendering | Askama compile-time server-side templates |
| Storage and search | SQLite with WAL and FTS5, through `rusqlite` |
| Email delivery | `lettre` async SMTP (rustls) and `reqwest` HTTPS APIs (Resend, Postmark, Mailgun, SendGrid, Brevo, MailerSend) |
| Markdown | `pulldown-cmark` with `ammonia` sanitization (`rel="ugc nofollow noopener noreferrer"` on external links) |
| Browser interactions | Self-hosted HTMX 2.0.4 (`static/js/htmx.min.js`) and lightweight vanilla JavaScript |
| Locales | Embedded EN/TR JSON resources with `serde` |

NeoForum is a single Rust crate that builds into a single executable. It does not require PostgreSQL, Redis, or a Node.js build step.

## Project layout

```text
src/
  main.rs               # Thin CLI entrypoint (`serve`, `backup`, `restore`, `doctor`)
  lib.rs                # Library crate root shared by the binary and `tests/`
  db/                   # SQLite migrations (`v1`..`v17`) and domain persistence (`users`, `nodes`, `threads`, `moderation`, `notifications`, `mail`)
  mail/                 # Multi-provider email engine (`providers.rs`, `templates.rs`, RFC 8058 headers, token hashing)
  models/               # Shared forum, user, admin, and pagination data structures
  web/
    routes.rs           # Modular Axum sub-routers (forum, account, auth, admin)
    context.rs          # Shared `AppState`, sessions, CSRF, locale helpers, and middlewares
    forum.rs            # Feeds, categories/sub-forums, threads, profiles, bookmarks, and `/sitemap.xml`
    actions.rs          # Posting, replies, editing, reactions, reports, search, drafts, and HTMX handlers
    account.rs          # `/account/*` profile, export, deletion, security, notifications, and `/email/unsubscribe`
    auth.rs             # Login, registration, logout, password recovery, and email verification
    install.rs          # First-run `/install` setup wizard
    admin/              # 8-section admin console (`mod` dashboard/settings groups/security/system, `forums`, `members`, `moderation`, `email`)
    forms.rs            # HTTP query and form payload types
    templates.rs        # Askama view models
  i18n.rs               # Locale loading and localized date/count formatting
  markdown.rs           # Markdown rendering, sanitization, and quote enhancement
  ops.rs                # Online SQLite + uploads `.tar.gz`/`.db` backup, restore, and doctor CLI operations
  permissions.rs        # Centralized Actor role and node-access authorization rules
  security.rs           # Security headers, pre-auth CSRF, rate limiting, configurable image uploads, and WebP conversion
tests/
  http_lifecycle.rs     # End-to-end HTTP integration test suite
locales/
  en.json               # English interface text
  tr.json               # Turkish interface text
templates/
  forum/                # Public forum layout and pages
  admin/                # 8-section administration console templates (area shells + `settings/{general,security,email,moderation,system}/` per-screen partials)
  auth/                 # Installer, login/register, recovery, email verification, and unsubscribe templates
  account/              # Member profile, security, notifications, and bookmarks templates
  partials/             # Reusable HTMX fragments, the shared reply composer, and inline SVG icon glyphs
static/
  css/                  # Modular stylesheets (`tokens`, `components`, `forum`, `admin`, `auth`)
  js/                   # Self-hosted `htmx.min.js` and vanilla JS helpers (`forum`, `thread_editor`, `admin`, `admin_navigation`, `password_ui`, `logo_upload`, `theme_init`, `analytics`, `auth_token`, `installer`)
  img/                  # Bundled UI assets (`neoforum-icon.png` and `reactions/` SVG icons)
docs/
  DEPLOYMENT.md         # Linux systemd, Caddy/Nginx HTTPS, backup/restore, and SQLite notes
  PROJECT_STRUCTURE.md  # Module boundaries and contribution notes
  ROADMAP.md            # Product and engineering roadmap
  SECURITY.md           # Security defaults and vulnerability reporting policy
  ASVS_REVIEW.md        # OWASP ASVS security-review tracker (not a certification)
```

For new interface copy, add the same key to both locale files and use `UiText` in the template or handler. Locale resources are embedded at build time, so rebuild and restart NeoForum after changing them. See [docs/PROJECT_STRUCTURE.md](docs/PROJECT_STRUCTURE.md).

## Development

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo install cargo-audit --version 0.23.0 --locked # once, for the RustSec dependency audit
cargo audit
git diff --check
```

## Contributing

Issues and pull requests are welcome. Keep changes focused, preserve the separation between handlers, permissions, database access, templates, and locale resources, and update documentation when behavior changes. For translation changes, keep both locale files in sync.

## About

NeoForum is a side project by [karacocukk](https://github.com/karacocukk), who also builds [NeoTiler](https://getneotiler.com), a native macOS window manager written in Swift.

## License

NeoForum's source code is released under the MIT License. See [LICENSE](LICENSE). The NeoForum name and logo (`static/img/neoforum-icon.png`) identify the official project and are excluded from the MIT License.
