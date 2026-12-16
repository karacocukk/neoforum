<p align="center">
  <img src="static/img/neoforum-icon.png" width="88" height="88" alt="NeoForum logo">
</p>

<h1 align="center">NeoForum</h1>

<p align="center">A free, self-hosted forum engine written in Rust: dense, classic forum pages on a single SQLite-backed binary.</p>

<p align="center">
  <a href="https://getneotiler.com/social"><img src="https://img.shields.io/badge/LIVE%20DEMO-getneotiler.com%2Fsocial-4D6B99?style=for-the-badge&logo=googlechrome&logoColor=white" alt="Live demo"></a>
  <a href="https://github.com/karacocukk/neoforum/releases/tag/v1.0.10"><img src="https://img.shields.io/badge/VERSION-1.0.10-142942?style=for-the-badge" alt="Version 1.0.10"></a>
  <a href="https://github.com/karacocukk/neoforum/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/karacocukk/neoforum/ci.yml?branch=main&style=for-the-badge&label=CI&logo=githubactions&logoColor=white" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/LICENSE-MIT-2F9E44?style=for-the-badge&logo=opensourceinitiative&logoColor=white" alt="MIT license"></a>
</p>

**Live demo:** NeoForum runs in production at [getneotiler.com/social](https://getneotiler.com/social), mounted under a `/social` subpath. [Create an account](https://getneotiler.com/social/register) to try it, report bugs, or share ideas.

![Latest discussions](docs/trending.png)

![Discussion thread](docs/thread.png)

## Contents

- [Why NeoForum](#why-neoforum)
- [Quick start](#quick-start)
- [Deploy it](#deploy-it)
- [Feature tour](#feature-tour)
- [Security and limitations](#security-and-limitations)
- [Technology](#technology)
- [Project layout](#project-layout)
- [Development and contributing](#development-and-contributing)
- [About and license](#about-and-license)

## Why NeoForum

- **One binary, zero services.** Rust, Axum, Askama, and SQLite compile into a single executable. No PostgreSQL, Redis, message queue, or JavaScript build pipeline.
- **A forum that feels like a forum.** Dense, scannable thread lists, fast pages, Markdown posts, image attachments, reactions, bookmarks, thread following, and notifications.
- **Moderation built in.** Report queue, recoverable Staff Trash, warnings, mutes, bans, audit log, and a centralized permission model.
- **Operator friendly.** First-run installer, a full administration console, a multi-provider email studio, and verified `.db` / `.tar.gz` backups from the admin panel or CLI.
- **Secure defaults.** Argon2id passwords, server-side sessions, CSRF protection, strict security headers, rate limiting, and optional Cloudflare Turnstile.
- **Deploy almost anywhere.** A single server or container, an optional URL subpath (`NEOFORUM_BASE_PATH`), and a built-in `GET /healthz` check.

## Quick start

You need a recent stable Rust toolchain.

```bash
git clone https://github.com/karacocukk/neoforum.git
cd neoforum
cargo run
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080). On first launch NeoForum redirects to `/install`, where you choose the language, name the forum, and create the administrator account. After that, open `/admin` to create the first forum sections.

Running this locally is the development path. For a production install on a server, see [Deploy it](#deploy-it).

### Docker

```bash
docker build -t neoforum .
docker run --rm -p 8080:8080 -v neoforum_data:/data neoforum
```

This is a quick local evaluation container. [Deploy it](#deploy-it) covers a persistent server installation with HTTPS.

### Configuration

By default NeoForum binds to `127.0.0.1:8080` and creates `neo_forum.db` in the working directory.

| Variable | Default | Description |
| --- | --- | --- |
| `NEOFORUM_BIND` | `127.0.0.1:8080` | Socket address to listen on (use `0.0.0.0:8080` in containers) |
| `NEOFORUM_BASE_PATH` | *(unset)* | Optional subpath mount prefix (for example `/social`) |
| `NEOFORUM_DB` | `neo_forum.db` | Path to the SQLite database file |
| `NEOFORUM_UPLOADS_DIR` | Sibling `uploads/` directory beside the database | Persistent directory for logos, avatars, and post images |
| `NEOFORUM_COOKIE_SECURE` | *(unset)* | Set to `1` over HTTPS to enable `Secure` cookies and HSTS |
| `NEOFORUM_TRUST_PROXY` | *(unset)* | Set to `1` behind a trusted reverse proxy for real client IPs |
| `NEOFORUM_TURNSTILE_SITE_KEY` | *(unset)* | Optional Turnstile site key fallback when the database setting is blank |
| `NEOFORUM_TURNSTILE_SECRET_KEY` | *(unset)* | Optional Turnstile secret fallback when the database setting is blank |
| `RUST_LOG` | `neo_forum=info` | Tracing log filter |

Uploaded files live in the persistent uploads directory. New post attachments are served through short, readable links; older posts keep their previous image URLs, and files from the legacy `static/uploads/` directory are copied into the persistent uploads directory at startup when needed.

### CLI and health checks

```bash
neo_forum serve                    # Start the HTTP server (default)
neo_forum doctor                   # Verify SQLite integrity, WAL mode, schema version, counts, and uploads
neo_forum backup backup.tar.gz     # Verified full archive (SQLite snapshot + uploads/)
neo_forum backup backup.db         # Online, WAL-safe, integrity-verified SQLite-only backup
neo_forum restore backup.tar.gz    # Restore DB + uploads (saves a rollback copy first)
neo_forum restore backup.db        # Restore a SQLite-only backup (saves a .bak copy first)
```

`GET /healthz` returns `200 OK` for container and reverse-proxy checks.

## Deploy it

NeoForum is designed for one small Linux server behind Caddy or Nginx: a single binary, SQLite on local SSD, and the `uploads/` directory beside the database. A starting point for small-to-medium communities:

| Resource | Minimum | Notes |
| --- | --- | --- |
| CPU | 1 vCPU | Size up for busy feeds and image conversion |
| Memory | 512 MB | Leave headroom for SQLite page cache and backups |
| Disk | 5 GB SSD | Grows with the database, uploads, and backup archives |
| Network | Public IPv4 + domain | Required for HTTPS through Caddy or Nginx |

Choose **Docker Compose** or **systemd** for the application, then put one of the HTTPS proxy examples in front of it. The full reference — environment variables, subpath mounts, backups, upgrades, and rollbacks — is [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

### Docker Compose

```bash
docker compose up -d --build
```

The repository's [`docker-compose.yml`](docker-compose.yml) builds the image, binds `127.0.0.1:8080` for a local reverse proxy, and keeps the database and uploads in the `neoforum_data` volume. Once TLS is in front of it, set `NEOFORUM_COOKIE_SECURE=1` and `NEOFORUM_TRUST_PROXY=1` in your shell or a `.env` file next to the compose file.

### systemd

```bash
cargo build --release
sudo useradd --system --home /var/lib/neoforum --shell /usr/sbin/nologin neoforum  # once
sudo mkdir -p /var/lib/neoforum
sudo chown -R neoforum:neoforum /var/lib/neoforum
sudo install -Dm755 target/release/neo_forum /opt/neoforum/neo_forum
sudo cp -r static /opt/neoforum/static
sudo cp deploy/neoforum.service /etc/systemd/system/neoforum.service
sudo systemctl daemon-reload
sudo systemctl enable --now neoforum
curl -fsS http://127.0.0.1:8080/healthz
```

The [`deploy/neoforum.service`](deploy/neoforum.service) unit stores the database and uploads under `/var/lib/neoforum` and already sets `NEOFORUM_COOKIE_SECURE=1` and `NEOFORUM_TRUST_PROXY=1` for an HTTPS proxy.

### HTTPS reverse proxy

Copy [`deploy/Caddyfile.example`](deploy/Caddyfile.example) (automatic TLS) or [`deploy/nginx.conf.example`](deploy/nginx.conf.example) (Certbot certificates), replace the domain, and point it at `127.0.0.1:8080`. The nginx example raises the upload body-size cap, and both show a commented subpath mount for `NEOFORUM_BASE_PATH`; the live demo runs under `/social` this way.

## Feature tour

### Forums and discussions

Thread creation, HTMX replies, post editing with edit markers, and page-aware permalinks (`/posts/{id}`). Feeds cover Latest, New posts, Unanswered, Popular, Followed, and Guides, with per-forum sorting, prefix and status filters, FTS5 search, and reaction-based reply sorting.

A hierarchical category / forum / sub-forum tree supports link forums, sibling ordering, visibility and read-only toggles, cycle protection, and per-node **View**, **Create thread**, and **Reply** permissions (`everyone`, `members`, `staff`, `admin`, `locked`). Rules are enforced across feeds, search, profiles, and direct routes.

### Rich editor and image attachments

The reply box, new-thread form, and edit-post form share one editor experience: auto-growing Markdown input, formatting tools, a mobile-friendly overflow menu, a searchable emoji picker, protected quote cards, and separate reply and multi-quote actions. Drafts are kept for replies, and compose-screen uploads attach to the selected forum.

Admins choose the per-file upload limit (64 KB–20 MB, default 2 MB); optional WebP conversion with automatic downscaling keeps large photos fast to upload and display, and images over 80 megapixels are rejected. Uploads are shared through short links, and existing posts keep their previous image URLs. Uploads respect rate limits, posting mutes, email-verification rules, and per-forum permissions; locked threads reject drafts and attachments.

### Accounts, roles and notifications

Argon2id passwords with common-password scoring, expiring server-side sessions, password reset with single-use hashed tokens, email verification, and a unified `/account/security` page for email/password changes, session revocation, and password-confirmed account deletion. Profiles support avatar uploads, bio, location, website, and signatures, and members can export their data as JSON.

Roles are centralized in `src/permissions.rs` for administrators, moderators, members, and guests. Members get reactions, bookmarks, thread following, per-thread drafts, a notification center for mentions, quotes, replies, and reactions, and email alerts for followed threads with RFC 8058 one-click unsubscribe.

### Moderation and administration

Moderators and admins can pin, lock, edit, move, hide, restore, and soft-delete threads or replies; issue warnings and expiring mutes; ban accounts with immediate session revocation; and work through a filterable report queue. Staff Trash keeps deleted content recoverable, permanent purge is admin-only, and every privileged action lands in the audit log. Moderators can use the moderation console without access to unrelated admin settings.

The administration console covers forum identity, navigation, membership and upload policies, announcements, analytics, security posture and Turnstile keys, the email studio, the forum tree, members, moderation, and system diagnostics with one-click verified backups. Sidebar groups link directly to the screen you need.

### Email studio

Configure outgoing mail with SMTP presets (Amazon SES, Gmail, Zoho, Fastmail, Microsoft 365, Migadu, Proton Mail) or native APIs (Resend, Postmark, Mailgun US/EU, SendGrid, Brevo, MailerSend). Five HTML and plaintext templates (`password_reset`, `email_verification`, `welcome`, `followed_reply`, `test_email`) include variable chips, a sandboxed desktop/mobile preview, test delivery, and delivery logs. Provider secrets are never echoed back to the browser.

### Responsive UI, localization and SEO

Compact mobile layout with a theme-aware slide-over drawer, tablet and desktop ranges that preserve dense thread rows, dark mode, a wide layout toggle, English and Turkish locales, and consistent control sizing across screens.

SEO coverage includes `/sitemap.xml`, `/robots.txt`, `/rss.xml`, per-forum RSS feeds, canonical slug redirects, `WebSite`, `DiscussionForumPosting`, `QAPage` (for solved threads with accepted answers), `ProfilePage`, and `BreadcrumbList` JSON-LD, Open Graph and Twitter/X cards, real local image dimensions with LCP priority, pagination self-canonicals, and `noindex` on auth, account, admin, empty/banned profile, filtered, sorted, and out-of-bounds pages.

## Security and limitations

Passwords are hashed with Argon2id; user-set passwords are 12 to 128 UTF-8 bytes and must pass common-password scoring. Sessions are server-side, rotated on sign-in, and revoked on logout, deletion, reset, bans, and privilege changes. Cookies are `HttpOnly` with purpose-specific `SameSite`; `NEOFORUM_COOKIE_SECURE=1` adds `Secure`, the `__Secure-` prefix, and HSTS. Every state-changing form enforces constant-time CSRF verification, responses carry CSP, `X-Frame-Options`, `nosniff`, `Referrer-Policy`, and `Permissions-Policy`, and requests are protected by a 64 KB body cap plus per-IP rate limits. See [docs/SECURITY.md](docs/SECURITY.md) for the policy and vulnerability reporting process.

NeoForum 1.0 is the stable core forum and operator-workflow release. Importers and API/extension infrastructure remain out of scope until a concrete source or integration consumer is selected. [docs/ASVS_REVIEW.md](docs/ASVS_REVIEW.md) tracks applicable OWASP ASVS 5.0.0 requirements as an engineering checklist, not a certification. Product and engineering work is tracked in [docs/ROADMAP.md](docs/ROADMAP.md).

## Technology

| Area | Technology |
| --- | --- |
| HTTP server | Axum, Tokio, Tower HTTP |
| HTML rendering | Askama compile-time server-side templates |
| Storage and search | SQLite with WAL and FTS5, through `rusqlite` |
| Email delivery | `lettre` async SMTP (rustls) and `reqwest` HTTPS APIs |
| Markdown | `pulldown-cmark` with `ammonia` sanitization |
| Browser interactions | Self-hosted HTMX 2.0.4 and lightweight vanilla JavaScript |
| Locales | Embedded EN/TR JSON resources with `serde` |

NeoForum is a single Rust crate that builds into one executable. It does not require PostgreSQL, Redis, or a Node.js build step.

## Project layout

```text
src/          # Rust modules: routes, handlers, database, permissions, security, ops
  web/admin/  # Administration handlers (settings, forums, members, moderation, email)
templates/    # Askama templates: forum, admin (incl. settings screens), auth, account, partials
static/       # CSS, self-hosted JavaScript, and bundled images
locales/      # en.json and tr.json interface text
tests/       # End-to-end HTTP integration tests
docs/         # Deployment, security, roadmap, ASVS review, structure notes, and index
deploy/       # systemd unit and Caddy/Nginx reverse-proxy examples
docker-compose.yml  # Single-service production Compose file
```

For module-by-module boundaries, template organization, the admin settings screen map, and contribution conventions, see [docs/PROJECT_STRUCTURE.md](docs/PROJECT_STRUCTURE.md).

## Development and contributing

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo install cargo-audit --version 0.23.0 --locked # once
cargo audit
git diff --check
```

Issues and pull requests are welcome. Keep changes focused, preserve the separation between handlers, permissions, database access, templates, and locale resources, and update documentation when behavior changes. For interface copy, add the same key to both locale files and use `UiText` in templates or handlers; locale resources are embedded at build time.

## About and license

NeoForum is a side project by [karacocukk](https://github.com/karacocukk), who also builds [NeoTiler](https://getneotiler.com), a native macOS window manager written in Swift.

NeoForum's source code is released under the MIT License. See [LICENSE](LICENSE). The NeoForum name and logo (`static/img/neoforum-icon.png`) identify the official project and are excluded from the MIT License. Release notes are recorded in [CHANGELOG.md](CHANGELOG.md).
