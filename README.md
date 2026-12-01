# NeoForum

NeoForum is a free, self-hosted forum project written in Rust. It aims to bring the dense, familiar layout of classic forums to a lightweight server-rendered application, with a simple first-run installer and room to grow through community contributions and, later, extensions.

> **Project status: early v0.1 prototype.** NeoForum can be installed, configured, and used for basic discussions. It is not production-ready yet: moderation, email verification, password recovery, backups, upgrades, migration tools, and several security and operations safeguards are still in development. Contributions and feedback are very welcome.

## What works today

- A first-run installer creates the forum identity and initial administrator account. It initializes the SQLite database automatically and starts with no demo categories, users, or discussions.
- Administrators can change the forum name and logo, choose the forum-wide interface language, and create forum sections from `/admin`.
- Members can register, sign in and out, create discussions, reply, quote posts, and react to replies.
- Forum pages include latest discussions, new posts, unanswered discussions, WikiPost, category listings, search, and reaction-based reply sorting.
- Discussion and forum URLs use readable slugs and canonical redirects.
- English and Turkish interface copy is stored in `locales/en.json` and `locales/tr.json`. The administrator selects one language for the whole forum; forum posts and replies remain in the language their authors write them.
- User-authored Markdown is rendered on the server and sanitized before display.
- The layout includes responsive styling, a dark theme option, and a wide layout option.

## Quick start

You need a recent stable Rust toolchain.

```bash
git clone https://github.com/karacocukk/neoforum.git
cd neoforum
cargo run
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080). On the first launch, NeoForum sends visitors to `/install`. Choose the interface language, enter the forum name, and create the initial administrator account. Then sign in at `/admin` to create forum sections before posting.

By default, NeoForum binds to `127.0.0.1:8080` and creates `neo_forum.db` in the working directory. You can override runtime configuration with environment variables:

| Variable | Default | Description |
| --- | --- | --- |
| `NEOFORUM_BIND` | `127.0.0.1:8080` | Socket address to listen on (use `0.0.0.0:8080` in containers) |
| `NEOFORUM_DB` | `neo_forum.db` | Path to the SQLite database file |
| `NEOFORUM_COOKIE_SECURE` | *(unset)* | Set to `1` when serving over HTTPS to enable the `Secure` cookie flag and HSTS |
| `NEOFORUM_TRUST_PROXY` | *(unset)* | Set to `1` only behind a trusted reverse proxy so rate limiting reads `X-Forwarded-For` / `X-Real-IP` |
| `RUST_LOG` | `neo_forum=info` | Tracing log filter |

A lightweight `GET /healthz` endpoint returns `200 OK` (`ok`) for container and reverse-proxy health checks. The same binary also includes built-in `backup`, `restore`, and `doctor` CLI commands; see [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md) for systemd, Caddy/Nginx HTTPS, and backup/rollback guides.

### Running with Docker

```bash
docker build -t neoforum .
docker run --rm -p 8080:8080 -v neoforum_data:/data neoforum
```

## Security and current limitations

Passwords are hashed with Argon2 (12 to 128 characters). Sessions are stored server-side, use 64-character random tokens, expire automatically, rotate on sign-in, and are sent in `HttpOnly` cookies with `SameSite=Strict` (plus `Secure` and HSTS when `NEOFORUM_COOKIE_SECURE=1`). All state-changing forms, including `/install`, `/login`, `/register`, posting, reactions, and administration actions, are protected by constant-time CSRF verification. Responses include security headers (`Content-Security-Policy`, `X-Frame-Options`, `X-Content-Type-Options`, `Referrer-Policy`, `Permissions-Policy`), a 64 KB body limit, and sliding-window rate limiting across auth, posting, reactions, and search. See [docs/SECURITY.md](docs/SECURITY.md) for reporting guidelines.

The project still needs further production hardening before live community use: email verification, password recovery, moderator permissions, moderation tools, backups, and upgrade procedures are still in development. Do not use this prototype as a production forum without reviewing and addressing these gaps.

## Screenshots

![Latest discussions](docs/trending.png)

![Discussion thread](docs/thread.png)

## Technology

| Area | Technology |
| --- | --- |
| HTTP server | Axum, Tokio, Tower HTTP |
| HTML rendering | Askama server-side templates |
| Storage and search | SQLite with WAL and FTS5, through rusqlite |
| Markdown | pulldown-cmark with ammonia sanitization |
| Browser interactions | HTMX and small amounts of JavaScript |
| Locales | JSON resources embedded into the binary with serde |

The application is a single Rust package and builds as a single server binary. It does not require a separate PostgreSQL, Redis, or JavaScript build service for the current feature set.

## Project layout

```text
src/
  main.rs              # Application startup and Axum routes
  db.rs                # SQLite schema, migrations, queries, and persistence
  i18n.rs              # Locale loading and localized date/count formatting
  markdown.rs          # Markdown rendering and sanitization
  models.rs            # Shared forum data structures
  ops.rs               # Online SQLite backup, restore, and doctor CLI operations
  permissions.rs       # Centralized Actor role and authorization rules
  security.rs          # Security headers, pre-auth CSRF, and rate limiting
  web/
    context.rs          # Shared state, sessions, and response helpers
    forum.rs            # Forum, category, thread, and feed pages
    actions.rs          # Posting, reactions, search, and HTMX handlers
    admin.rs            # Installer, accounts, and administration
    forms.rs            # HTTP query and form types
    templates.rs        # Askama view models
locales/
  en.json               # English interface text
  tr.json               # Turkish interface text
templates/              # Askama HTML templates and HTMX partials
static/                 # CSS and the default NeoForum icon
docs/
  DEPLOYMENT.md         # Linux systemd, Caddy/Nginx HTTPS, backup/restore, and SQLite notes
  PROJECT_STRUCTURE.md  # Module boundaries and contribution notes
  ROADMAP.md            # Product and engineering roadmap
  SECURITY.md           # Security defaults and vulnerability reporting policy
```

For new interface copy, add the same key to both locale files and use `UiText` in the template or handler. Locale resources are embedded at build time, so rebuild and restart NeoForum after changing them. See [Project structure and contribution notes](docs/PROJECT_STRUCTURE.md).

## Development

```bash
cargo fmt --all
cargo check --offline
git diff --check
```

Email delivery, automated migration/import, and broader production deployment workflows are planned work; see the [roadmap](docs/ROADMAP.md).

## Contributing

Issues and pull requests are welcome. Keep changes focused, preserve the separation between handlers, database access, templates, and locale resources, and update the documentation when behavior changes. For translation changes, keep both locale files in sync.

## About

NeoForum is a side project by [karacocukk](https://github.com/karacocukk), who also builds [NeoTiler](https://getneotiler.com), a native macOS window manager written in Swift.

## License

NeoForum's source code is released under the MIT License. See [LICENSE](LICENSE). The NeoForum name and logo (`static/neoforum-icon.png`) identify the official project and are excluded from the MIT License.
