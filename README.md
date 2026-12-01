# NeoForum

NeoForum is a free, self-hosted forum engine written in Rust. It brings the dense, scannable layout of classic technology forums to a single lightweight server-rendered binary backed by SQLite, with a first-run installer, built-in moderation, online backups, and zero frontend JavaScript build pipeline.

> **Project status: active `v0.1` alpha.** NeoForum includes accounts, profiles, avatar & logo uploads, a hierarchical category/forum node tree, a 6-section admin console, moderation, pagination, bookmarks, security hardening, and verified SQLite backup/restore tooling. Email verification, password recovery, post attachments, community importers, and the extension API are still on the roadmap. Contributions and feedback are welcome.

## What works today

- **First-run setup & 6-section admin console:** `/install` detects browser language (`EN` / `TR`), uploads a custom logo, checks live password strength, and creates the initial administrator with zero seeded demo clutter. From `/admin`, administrators get an overview dashboard, general & policy settings (tagline, open/closed registrations, new-account cooldown, site-wide announcement banner), a hierarchical node tree, member search/filtering/session revocation, a filterable report queue & audit log, and live SQLite health diagnostics with 1-click verified `.db` backup downloads.
- **Hierarchical node tree:** Organize communities with **Categories** (section headers), **Forums**, nested **Sub-forums**, and **Link forums**, with sibling display ordering, visibility/read-only toggles, cycle protection, and safe thread-migration deletion.
- **Accounts, profiles & security center:** Argon2 password hashing, show/hide password toggles with live strength & match feedback, server-side expiring sessions, unified member profiles (`/u/{username}`) with custom PNG/JPEG/WebP avatar uploads, bio, location, HTTPS website, and forum signatures, persistent post bookmarks (`/bookmarks`), and `/account/security` for verified email/password changes and revoking other device sessions.
- **Discussions & daily navigation:** Creating threads, HTMX replies, collapsible quotes, post editing (with `edited_at` markers and FTS5 sync), reactions, pagination (`25` threads/page, `20` posts/page), direct page-aware post permalinks (`/posts/{id}`), Latest / New posts / Unanswered / WikiPost feeds, FTS5 search, reaction-based reply sorting, and canonical slug redirects (`/threads/{slug}.{id}/`).
- **Roles & moderation:** Centralized server-side `Actor` permissions (`src/permissions.rs`) for administrators, moderators, members, and guests. Moderators and admins can pin, lock, edit, and delete threads or replies, resolve, dismiss, or delete-and-resolve member reports, and ban/unban accounts with immediate session revocation and `moderation_logs` audit entries.
- **Built-in operations CLI:** Single binary with `serve`, `backup` (WAL-safe `VACUUM INTO` + integrity verification), `restore` (pre-restore rollback copy + integrity check), and `doctor` diagnostics, plus versioned `schema_migrations` (`v1` to `v5`), `GET /healthz`, and `Dockerfile`.
- **Localization & classic UI:** English and Turkish interface copy (`locales/en.json` and `locales/tr.json`) embedded at compile time, sanitized server-rendered Markdown (`pulldown-cmark` + `ammonia`), responsive styling, dark mode, and wide layout toggle.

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
| `NEOFORUM_DB` | `neo_forum.db` | Path to the SQLite database file |
| `NEOFORUM_COOKIE_SECURE` | *(unset)* | Set to `1` when serving over HTTPS to enable `Secure` cookies and HSTS |
| `NEOFORUM_TRUST_PROXY` | *(unset)* | Set to `1` only behind a trusted reverse proxy so rate limiting reads `X-Forwarded-For` / `X-Real-IP` |
| `RUST_LOG` | `neo_forum=info` | Tracing log filter |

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

Remaining work before a `1.0` production release includes email verification, password recovery, post media attachments, per-category granular permissions, community migration importers, and a full OWASP ASVS review. Track progress in [docs/ROADMAP.md](docs/ROADMAP.md).

## Screenshots

![Latest discussions](docs/trending.png)

![Discussion thread](docs/thread.png)

## Technology

| Area | Technology |
| --- | --- |
| HTTP server | Axum, Tokio, Tower HTTP |
| HTML rendering | Askama compile-time server-side templates |
| Storage and search | SQLite with WAL and FTS5, through `rusqlite` |
| Markdown | `pulldown-cmark` with `ammonia` sanitization (`rel="noopener noreferrer ugc"`) |
| Browser interactions | HTMX and lightweight vanilla JavaScript |
| Locales | Embedded EN/TR JSON resources with `serde` |

NeoForum is a single Rust crate that builds into a single executable. It does not require PostgreSQL, Redis, or a Node.js build step.

## Project layout

```text
src/
  main.rs              # CLI subcommands, Axum router, and E2E HTTP integration tests
  db.rs                # SQLite schema, versioned migrations, queries, and persistence
  i18n.rs              # Locale loading and localized date/count formatting
  markdown.rs          # Markdown rendering, sanitization, and quote enhancement
  models.rs            # Shared forum data structures and pagination
  ops.rs               # Online SQLite backup, restore, and doctor CLI operations
  permissions.rs       # Centralized Actor role and authorization rules
  security.rs          # Security headers, pre-auth CSRF, rate limiting, and safe image uploads
  web/
    context.rs          # Shared state, sessions, and response helpers
    forum.rs            # Forum list, category/sub-forum, thread, profile, and bookmark pages
    actions.rs          # Posting, editing, moderation, account settings, bookmarks, and HTMX handlers
    admin.rs            # Installer, 6-section admin console, node tree, roles, reports, and online backup
    forms.rs            # HTTP query and form types
    templates.rs        # Askama view models
locales/
  en.json               # English interface text
  tr.json               # Turkish interface text
templates/              # Askama HTML templates and HTMX partials
static/                 # CSS, vanilla JS helpers (admin, logo/avatar upload, password UI), and icon
docs/
  DEPLOYMENT.md         # Linux systemd, Caddy/Nginx HTTPS, backup/restore, and SQLite notes
  PROJECT_STRUCTURE.md  # Module boundaries and contribution notes
  ROADMAP.md            # Product and engineering roadmap
  SECURITY.md           # Security defaults and vulnerability reporting policy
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

NeoForum's source code is released under the MIT License. See [LICENSE](LICENSE). The NeoForum name and logo (`static/neoforum-icon.png`) identify the official project and are excluded from the MIT License.
