# Deploying and Operating NeoForum

NeoForum compiles into a single Rust binary backed by SQLite in WAL mode. It is designed for straightforward single-server deployments behind a TLS-terminating reverse proxy such as Caddy or Nginx.

## 1. Environment Variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `NEOFORUM_BIND` | `127.0.0.1:8080` | Socket address to listen on (`0.0.0.0:8080` inside containers) |
| `NEOFORUM_BASE_PATH` | *(unset / root)* | Optional subpath mount prefix such as `/social` or `/forum` |
| `NEOFORUM_DB` | `neo_forum.db` | SQLite database file path |
| `NEOFORUM_UPLOADS_DIR` | Sibling `uploads/` directory beside `NEOFORUM_DB` | Optional persistent directory for logos, avatars, and post images |
| `NEOFORUM_COOKIE_SECURE` | *(unset)* | Set to `1` behind HTTPS to enable `Secure` cookies with the `__Secure-` prefix and one-year HSTS; leave unset for local HTTP development only |
| `NEOFORUM_TRUST_PROXY` | *(unset)* | Set to `1` only behind a trusted reverse proxy so rate limits read `X-Forwarded-For` / `X-Real-IP` |
| `NEOFORUM_TURNSTILE_SITE_KEY` | *(unset)* | Optional Cloudflare Turnstile public site key; used when the database setting is blank |
| `NEOFORUM_TURNSTILE_SECRET_KEY` | *(unset)* | Optional Cloudflare Turnstile secret; used when the database setting is blank |
| `RUST_LOG` | `neo_forum=info` | Structured tracing log filter |

## 2. Linux `systemd` Service

Build a release binary (`cargo build --release`) and place `target/release/neo_forum` plus the `static/` directory in `/opt/neoforum`, with persistent data under `/var/lib/neoforum`. By default, uploads are stored in `/var/lib/neoforum/uploads` beside the database, so the existing `ReadWritePaths=/var/lib/neoforum` permission covers image uploads:

```ini
[Unit]
Description=NeoForum Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=neoforum
Group=neoforum
WorkingDirectory=/opt/neoforum
Environment=NEOFORUM_BIND=127.0.0.1:8080
Environment=NEOFORUM_DB=/var/lib/neoforum/neo_forum.db
Environment=NEOFORUM_COOKIE_SECURE=1
Environment=NEOFORUM_TRUST_PROXY=1
Environment=RUST_LOG=neo_forum=info
ExecStart=/opt/neoforum/neo_forum serve
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ReadWritePaths=/var/lib/neoforum

[Install]
WantedBy=multi-user.target
```

Enable and start:

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now neoforum
curl -fsS http://127.0.0.1:8080/healthz
```

## 3. HTTPS Reverse Proxy

### Caddy (automatic TLS)

```caddyfile
forum.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

### Nginx

```nginx
server {
    listen 443 ssl http2;
    server_name forum.example.com;

    # TLS certificates managed by certbot or your CA
    ssl_certificate     /etc/letsencrypt/live/forum.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/forum.example.com/privkey.pem;
    ssl_protocols TLSv1.2 TLSv1.3;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

Always set `NEOFORUM_COOKIE_SECURE=1` and `NEOFORUM_TRUST_PROXY=1` when serving behind Caddy or Nginx so cookies carry the `Secure` flag, HSTS is enabled, and per-IP rate limiting tracks real client IPs rather than `127.0.0.1`.

Registration Turnstile protection is optional. Configure both keys under **Admin → Security → Cloudflare Turnstile** (`/admin/settings/security/turnstile`), or provide both environment variables above. Database values take precedence over environment values. The registration widget and server-side Cloudflare Siteverify check are enabled only when both effective keys are present; leaving both unset keeps registration usable without an external challenge. To disable environment-provided keys, remove them from the service environment and restart NeoForum.

## 4. Docker Compose

```yaml
services:
  neoforum:
    build: .
    restart: unless-stopped
    ports:
      - "127.0.0.1:8080:8080"
    environment:
      NEOFORUM_BIND: "0.0.0.0:8080"
      NEOFORUM_DB: "/data/neo_forum.db"
      NEOFORUM_COOKIE_SECURE: "1"
      NEOFORUM_TRUST_PROXY: "1"
    volumes:
      - neoforum_data:/data
    healthcheck:
      test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/healthz"]
      interval: 30s
      timeout: 5s
      retries: 3

volumes:
  neoforum_data:
```

## 5. Backups, Diagnostics, and Restore

NeoForum ships built-in CLI commands in the same binary:

```bash
# Check SQLite integrity, WAL mode, schema version, and forum counts
NEOFORUM_DB=/var/lib/neoforum/neo_forum.db ./neo_forum doctor

# Take a coordinated full backup archive (verified SQLite snapshot + uploaded images)
NEOFORUM_DB=/var/lib/neoforum/neo_forum.db ./neo_forum backup /var/backups/neoforum-$(date +%F).tar.gz

# Or take a single-file SQLite-only backup
NEOFORUM_DB=/var/lib/neoforum/neo_forum.db ./neo_forum backup /var/backups/neoforum-$(date +%F).db

# Stop the server before restoring, then verify and restore (auto-detects .tar.gz or .db)
sudo systemctl stop neoforum
NEOFORUM_DB=/var/lib/neoforum/neo_forum.db ./neo_forum restore /var/backups/neoforum-2026-12-01.tar.gz
sudo systemctl start neoforum
```

Notes on `backup` and `restore`:

- `.tar.gz` archives bundle a verified online SQLite `VACUUM INTO` snapshot together with the configured `uploads/` directory (`manifest.json`, `neo_forum.db`, and `uploads/...`). Restoring a `.tar.gz` archive verifies SQLite integrity first, saves an automatic `.pre-restore-<timestamp>.tar.gz` rollback archive, clears stale `-wal` / `-shm` sidecars, restores both database and uploads cleanly, and rejects path traversal or non-regular tar entries.
- `.db` backups use SQLite's `VACUUM INTO` + `PRAGMA integrity_check` for database-only snapshots and save a `.pre-restore-<timestamp>.bak` rollback copy on restore.
- Administrators can download either a full `.tar.gz` archive or a `.db` snapshot directly from **Admin -> System & Backup**.

## 6. Upgrade and Rollback Procedure

NeoForum `1.0.x` uses forward-only SQLite migrations. The current development schema is `v19`; releases up to `1.0.2` use `v17`. In-place upgrades are supported from the latest pre-1.0 database at schema `v17`; schema `v17` upgrades to `v18` by adding the `forum_moderators` table, and `v18` upgrades to `v19` by adding `thread_tags` and backfilling existing thread prefixes. Schema `v16` upgrades through the tested `v17` compatibility migration. Earlier schema versions have migration code, but are outside the tested 1.0 compatibility guarantee; validate those upgrades against a copy of a full backup first. Within the `1.x` line, releases use ordered forward-only migrations and preserve existing account and discussion data. Database downgrades are not supported.

1. Take a verified full backup before upgrading: `neo_forum backup /var/backups/pre-upgrade.tar.gz`. The supported forward path runs versioned SQLite migrations when the new binary starts; the current release migration path includes schema v16 compatibility repairs, the v18 `forum_moderators` table, and the v19 `thread_tags` table with prefix backfill.
2. Stop the running service (`sudo systemctl stop neoforum`).
3. Replace the `neo_forum` binary and `static/` directory with the new release. Keep the database and uploads directory together (or back both up); database backups do not include uploaded image files.
4. Start the service (`sudo systemctl start neoforum`) and verify `neo_forum doctor` reports the expected schema version and `GET /healthz` succeeds.
5. To roll back, stop the service, restore the previous binary and `static/`, run `neo_forum restore /var/backups/pre-upgrade.tar.gz`, and start the service. The full archive restores the database and uploads together.

When upgrading from a build that used unprefixed cookie names, the first release configured with `NEOFORUM_COOKIE_SECURE=1` switches to `__Secure-` cookie names. Existing browser sessions will need to sign in again once; the server-side accounts and data are unchanged. Refresh any open login, install, or recovery forms after the upgrade so they receive the new CSRF cookie.

Release workflows publish versioned Linux binaries with SHA-256 checksums and versioned container tags when a `vMAJOR.MINOR.PATCH` tag is pushed. The workflow refuses to replace an existing versioned release or image tag. Verify the checksum before installing a downloaded binary. Rolling `latest` images are a development convenience and are not a substitute for pinning a version tag.

## 7. SQLite / WAL Operational Limits

- SQLite in WAL mode supports high read concurrency and handles small-to-medium single-node communities comfortably on a single VPS with fast local SSD storage.
- Keep `NEOFORUM_DB` on a local filesystem (avoid NFS or network block mounts with unreliable file locking).
- Only one NeoForum server process should write to the same SQLite database file at a time.
