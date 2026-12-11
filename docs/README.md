# Documentation

Start with the repository [README](../README.md) for an overview and a quick local run. The guides below cover operating a real installation.

| Document | What it covers |
| --- | --- |
| [DEPLOYMENT.md](DEPLOYMENT.md) | Minimum hardware, environment variables, systemd, Caddy/Nginx HTTPS, Docker Compose, subpath mounts, backups, upgrades, and rollbacks |
| [SECURITY.md](SECURITY.md) | Supported versions, vulnerability reporting, input rules, rate limits, sessions/cookies, data and log retention |
| [ASVS_REVIEW.md](ASVS_REVIEW.md) | Internal OWASP ASVS 5.0.0 requirement tracker with code and local evidence, not a certification |
| [ROADMAP.md](ROADMAP.md) | Release phases, the core-versus-extension boundary, and deferred post-1.0 work |
| [PROJECT_STRUCTURE.md](PROJECT_STRUCTURE.md) | Module map, template and locale organization, the admin settings screen list, and change conventions |

Ready-to-use deployment files live at the repository root and in `deploy/`:

- [`docker-compose.yml`](../docker-compose.yml) — single-service build with a persistent data volume and health check.
- [`deploy/neoforum.service`](../deploy/neoforum.service) — systemd unit.
- [`deploy/Caddyfile.example`](../deploy/Caddyfile.example) and [`deploy/nginx.conf.example`](../deploy/nginx.conf.example) — TLS reverse-proxy examples, including a subpath mount.

Project-wide documents sit at the repository root: [README](../README.md), [CHANGELOG](../CHANGELOG.md), [CONTRIBUTING](../CONTRIBUTING.md), and [LICENSE](../LICENSE).
