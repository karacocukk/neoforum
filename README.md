# NeoForum

NeoForum is a free, self-hosted forum engine written in Rust. It brings the dense, scannable layout of classic technology forums to a single lightweight server-rendered binary backed by SQLite, with a first-run installer, built-in moderation, online backups, and zero frontend JavaScript build pipeline.

> **Live in production:** NeoForum is now running live at **[getneotiler.com/social](https://getneotiler.com/social)** (mounted under a `/social` subpath) and is actively developed in the open on our real community. If you want to test it out, report bugs, share ideas, or contribute, feel free to [create an account](https://getneotiler.com/social/register) and join us there.
>
> **Project status: active `v0.1` alpha.** NeoForum includes accounts, profiles, avatar & logo uploads, a hierarchical category/forum node tree with per-node access permissions, a 7-section admin console, a multi-provider email & HTML template studio, password recovery, email verification, moderation, pagination, per-user toggleable SVG reactions, bookmarks, guarded post image attachments, personal notifications, a rich Quick Reply editor, JSON-LD structured data, subpath mounting (`NEOFORUM_BASE_PATH`), `/sitemap.xml`, security hardening, and verified SQLite backup/restore tooling. Community importers and the extension API remain on the roadmap. Contributions and feedback are welcome.

## What works today

- **First-run setup & 7-section admin console:** `/install` detects browser language (`EN` / `TR`), uploads a custom logo, checks live password strength, and creates the initial administrator with zero seeded demo clutter. From `/admin`, administrators get an overview dashboard, general & policy settings (tagline, open/closed registrations, new-account cooldown, site-wide announcement banner, logo URL/upload, and optional mobile-drawer social links), an outgoing email & HTML template studio, a hierarchical node tree, member search/filtering/session revocation, a filterable report queue & audit log, and live SQLite health diagnostics with 1-click verified `.db` backup downloads. Drawer links support Website, X, Facebook, LinkedIn, YouTube, GitHub, and Discord; blank entries are omitted and saved URLs are restricted to HTTP or HTTPS. Logo previews resolve correctly when the forum is mounted below a URL subpath.
- **Integrated account access:** Login and registration use forum-aligned responsive forms, and registration can optionally enable Cloudflare Turnstile from admin settings or environment variables. Challenges are verified server-side; fresh installs remain challenge-free until both keys are configured.
- **Hierarchical node tree & granular permissions:** Organize communities with **Categories** (section headers), **Forums**, nested **Sub-forums**, and **Link forums**, with sibling display ordering, visibility/read-only toggles, cycle protection, safe thread-migration deletion, and per-node **View** (`everyone`, `members`, `staff`, `admin`), **Create thread**, and **Reply** (`members`, `staff`, `admin`, `locked`) access rules enforced server-side across feeds, search, profiles, and direct routes with cascading parent-category visibility.
- **Multi-provider email & template studio (`/admin/email`):** Configure outgoing email from the admin panel with **SMTP** (STARTTLS / Implicit TLS / Plain plus 1-click presets for Amazon SES, Gmail, Zoho, Fastmail, Microsoft 365, Migadu, and Proton Mail) or native HTTPS APIs (**Resend**, **Postmark**, **Mailgun US/EU**, **SendGrid**, **Brevo**, **MailerSend**). API secrets are isolated per provider and never echoed back to the browser. Includes 4 editable HTML & plaintext templates (`password_reset`, `email_verification`, `welcome`, `test_email`) with clickable variable chips, a live sandboxed Desktop/Mobile preview, 1-click test delivery, and a delivery log.
- **Accounts, recovery, verification & security center:** Argon2 password hashing, show/hide password toggles with live strength & match feedback, server-side expiring sessions, self-service password reset (`/forgot-password`, `/reset-password/{token}` with single-use SHA-256 hashed tokens and automatic session revocation), email verification (`/verify-email/{token}` with optional verified-email posting requirement and welcome emails), unified member profiles (`/u/{username}`) with custom PNG/JPEG/WebP avatar uploads, bio, location, HTTPS website, and forum signatures, persistent post bookmarks (`/bookmarks`), and `/account/security` for verified email/password changes and revoking other device sessions. The avatar/name link opens the member profile directly; account, bookmarks, following, notifications, and security links live in the profile navigation with member breadcrumbs.
- **Discussions & daily navigation:** Creating threads, HTMX replies, post editing (with `edited_at` markers and FTS5 sync), per-user toggleable reactions (`Like`, `Love`, `Haha`, `Wow`, `Helpful`) with vector SVG icons, pagination (`25` threads/page, `20` posts/page), direct page-aware post permalinks (`/posts/{id}`), Latest / New posts / Unanswered / Guides feeds, FTS5 search, reaction-based reply sorting, `/sitemap.xml` discovery, and canonical slug redirects (`/threads/{slug}.{id}/`). Mark-all-read is an authenticated CSRF-protected `POST` action beside category links in the secondary navigation; notification read links remain read-only. Long quotes collapse with a centered, localized “Show more” control.
- **Quick Reply editor:** A growing editor with formatting tools, image attachments, and distinct reply and multi-quote actions. Quotes appear as protected, shaded cards with the caret placed in editable text around them; newly inserted quotes include the full source post. Sent replies clear their saved draft. Attachment uploads are rate-limited and honor posting mutes and email-verification requirements; new-thread uploads use category create permission, while reply uploads require an open thread and reply access. Locked threads reject reply drafts and attachments.
- **Roles & moderation:** Centralized server-side `Actor` permissions (`src/permissions.rs`) for administrators, moderators, members, and guests. Guests do not see Report, reactions, Bookmark, Quote, or Reply controls; Quote/Reply also stay hidden whenever the viewer cannot reply. Moderators and admins can pin, lock, edit, move, and delete threads or replies, review and resolve member reports, and moderate accounts, with `moderation_logs` audit entries. Moderators can use the report queue without access to unrelated administration settings. Non-moderators cannot react to, report, or bookmark hidden posts. Members can edit and delete their own replies; they cannot delete an entire thread, and the first post is protected from individual deletion.
- **Built-in operations CLI:** Single binary with `serve`, `backup` (WAL-safe `VACUUM INTO` + integrity verification), `restore` (pre-restore rollback copy + integrity check), and `doctor` diagnostics, plus versioned `schema_migrations` (`v1` to `v7`), `GET /healthz`, and `Dockerfile`.
- **Responsive navigation & mobile drawer:** Below 768px, the header becomes a compact single row and opens a full-height, theme-aware slide-over drawer with grouped primary navigation, configured custom links, dynamic forum shortcuts, and member actions. Its pinned header uses the configured site logo/name or a fallback monogram; its optional social footer appears only when links are configured. Drawer links use 44px touch targets and shared monochrome SVG glyphs, reused by the thread share bar. The brand shortens to “Social” below 360px. Tablet layouts from 768px through 1023px keep forum, thread, installer, and admin views usable while desktop layouts at 1024px and above retain their layout.
- **Responsive layout & localization:** English and Turkish interface copy (`locales/en.json` and `locales/tr.json`) is embedded at compile time. Feed/category headers, scrollable tabs, thread rows, menus, search suggestions, editor popovers, tables, and long URLs adapt to narrow screens; the thread list keeps reply and latest-activity metadata visible on mobile. The interface also includes sanitized server-rendered Markdown (`pulldown-cmark` + `ammonia`), modular CSS bundles, dark mode, and a wide layout toggle. Post action footers render only when the viewer has an available action, with no divider line or empty guest footer; profile navigation avoids duplicating the posts section, and the site footer separator renders cleanly.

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

Uploaded images keep their existing `/static/uploads/...` URLs. Existing files in the legacy `static/uploads/` directory are copied into the persistent uploads directory at startup when needed.

### CLI commands

The same binary runs the server and handles SQLite operations:

```bash
neo_forum serve                 # Start the HTTP server (default)
neo_forum doctor                # Verify SQLite integrity, WAL mode, schema version, and counts
neo_forum backup backup.db      # Take an online, WAL-safe, integrity-verified backup
neo_forum restore backup.db     # Verify and restore a backup (saves a .bak rollback copy first)
```

A lightweight `GET /healthz` endpoint returns `200 OK` (`ok`) for container and reverse-proxy health checks. See [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for Linux `systemd`, Caddy/Nginx HTTPS, Docker Compose, and upgrade/rollback guides.

### Running with Docker

```bash
docker build -t neoforum .
docker run --rm -p 8080:8080 -v neoforum_data:/data neoforum
```

## Security and current limitations

Passwords are hashed with Argon2 (12 to 128 characters). Sessions are stored server-side, use 64-character random tokens, expire automatically, rotate on sign-in, and are revoked immediately on logout, role changes, or bans. Cookies use `HttpOnly` and `SameSite=Strict` (plus `Secure` and HSTS when `NEOFORUM_COOKIE_SECURE=1`). All state-changing forms, including `/install`, `/login`, `/register`, posting, editing, bookmarks, reports, reactions, and moderation actions, enforce constant-time CSRF verification. Responses include `Content-Security-Policy`, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`, and `Permissions-Policy`, backed by a 64 KB global body cap and per-IP sliding-window rate limits. See [docs/SECURITY.md](docs/SECURITY.md) for vulnerability reporting guidelines.

Remaining work before a `1.0` production release includes community migration importers, an extension API, and verification of applicable security controls. [docs/ASVS_REVIEW.md](docs/ASVS_REVIEW.md) tracks the initial OWASP ASVS 5.0.0 applicability review; it is an engineering checklist, not a certification or independent penetration test. Track product and engineering work in [docs/ROADMAP.md](docs/ROADMAP.md).

## Screenshots

![Latest discussions](docs/trending.png)

![Discussion thread](docs/thread.png)

## Technology

| Area | Technology |
| --- | --- |
| HTTP server | Axum, Tokio, Tower HTTP |
| HTML rendering | Askama compile-time server-side templates |
| Storage and search | SQLite with WAL and FTS5, through `rusqlite` |
| Email delivery | `lettre` async SMTP (rustls) and `reqwest` HTTPS APIs (Resend, Postmark, Mailgun, SendGrid, Brevo, MailerSend) |
| Markdown | `pulldown-cmark` with `ammonia` sanitization (`rel="noopener noreferrer ugc"`) |
| Browser interactions | HTMX and lightweight vanilla JavaScript |
| Locales | Embedded EN/TR JSON resources with `serde` |

NeoForum is a single Rust crate that builds into a single executable. It does not require PostgreSQL, Redis, or a Node.js build step.

## Project layout

```text
src/
  main.rs               # Thin CLI entrypoint (`serve`, `backup`, `restore`, `doctor`)
  lib.rs                # Library crate root shared by the binary and `tests/`
  db/                   # SQLite migrations (`v1`..`v7`) and domain persistence (`users`, `nodes`, `threads`, `moderation`, `mail`)
  mail/                 # Multi-provider email engine (`providers.rs`, `templates.rs`, token hashing)
  models/               # Shared forum, user, admin, and pagination data structures
  web/
    routes.rs           # Modular Axum sub-routers (forum, account, auth, admin)
    context.rs          # Shared `AppState`, sessions, CSRF, locale helpers, and middlewares
    forum.rs            # Feeds, categories/sub-forums, threads, profiles, and bookmarks
    actions.rs          # Posting, replies, editing, reactions, reports, search, and HTMX handlers
    account.rs          # `/account/*` profile, security, verification resend, and session controls
    auth.rs             # Login, registration, logout, password recovery, and email verification
    install.rs          # First-run `/install` setup wizard
    admin/              # 7-section admin console (`mod`, `forums`, `members`, `moderation`, `email`)
    forms.rs            # HTTP query and form payload types
    templates.rs        # Askama view models
  i18n.rs               # Locale loading and localized date/count formatting
  markdown.rs           # Markdown rendering, sanitization, and quote enhancement
  ops.rs                # Online SQLite backup, restore, and doctor CLI operations
  permissions.rs        # Centralized Actor role and node-access authorization rules
  security.rs           # Security headers, pre-auth CSRF, rate limiting, and safe image uploads
tests/
  http_lifecycle.rs     # End-to-end HTTP integration test suite
locales/
  en.json               # English interface text
  tr.json               # Turkish interface text
templates/
  forum/                # Public forum layout and pages
  admin/                # Administration console templates
  auth/                 # Installer, login/register, recovery, and email verification templates
  account/              # Member profile, security, and bookmarks templates
  partials/             # Reusable HTMX fragments and shared social icon glyphs
static/
  css/                  # Modular stylesheets (`tokens`, `components`, `forum`, `admin`, `auth`)
  js/                   # Lightweight vanilla JS helpers (`admin`, `password_ui`, `logo_upload`, `installer`)
  img/                  # Bundled UI assets (`neoforum-icon.png`)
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
cargo clippy --all-targets -- -D warnings
cargo test --offline
git diff --check
```

## Contributing

Issues and pull requests are welcome. Keep changes focused, preserve the separation between handlers, permissions, database access, templates, and locale resources, and update documentation when behavior changes. For translation changes, keep both locale files in sync.

## About

NeoForum is a side project by [karacocukk](https://github.com/karacocukk), who also builds [NeoTiler](https://getneotiler.com), a native macOS window manager written in Swift.

## License

NeoForum's source code is released under the MIT License. See [LICENSE](LICENSE). The NeoForum name and logo (`static/img/neoforum-icon.png`) identify the official project and are excluded from the MIT License.
