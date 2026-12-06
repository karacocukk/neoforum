# Security Policy

## Project Status

NeoForum is currently an early `v0.1` prototype under active development. Security hardening is in progress, and we recommend reviewing the open items in [ROADMAP.md](ROADMAP.md) before deploying NeoForum on the public internet.

## Supported Versions

| Version | Supported |
| --- | --- |
| `main` (`0.1.x`) | Yes (best-effort fixes) |

## Reporting a Vulnerability

Please do **not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through GitHub's **Security Advisories** ("Report a vulnerability") feature on [github.com/karacocukk/neoforum/security](https://github.com/karacocukk/neoforum/security).

When reporting an issue, please include:

- A clear description of the vulnerability and its potential impact.
- Steps to reproduce or a minimal proof of concept.
- Affected routes, files, or configuration flags (such as `NEOFORUM_COOKIE_SECURE` or `NEOFORUM_TRUST_PROXY`).

We aim to acknowledge reports within 72 hours and coordinate a fix before public disclosure.

## Security Defaults & Deployment Guidance

- **Passwords:** Hashed with Argon2 (`argon2` crate) with a 12 to 128 character policy.
- **Sessions:** 64-character random tokens stored server-side in SQLite with 14-day expiry, revoked on logout, and rotated when signing in or registering with a prior session cookie.
- **Cookies:** Sent with `HttpOnly` and `SameSite=Strict`. Set `NEOFORUM_COOKIE_SECURE=1` when serving behind HTTPS to enable both the `Secure` cookie attribute and HSTS (`Strict-Transport-Security`).
- **CSRF Protection:** All authenticated state-changing forms and HTMX requests require a per-session CSRF token verified in constant time. Pre-authentication forms (`/install`, `/login`, `/admin/login`, `/register`) use a double-submit `HttpOnly` `SameSite=Strict` cookie token.
- **Rate Limiting & Body Limits:** Sliding-window per-IP rate limits protect authentication, posting, reactions, and search endpoints, alongside a 64 KB global request body cap. Set `NEOFORUM_TRUST_PROXY=1` only when NeoForum runs behind a trusted reverse proxy that overwrites `X-Forwarded-For` / `X-Real-IP`.
- **Content Sanitization & Headers:** User Markdown is sanitized with `ammonia` (`http`, `https`, and `mailto` schemes only, `rel="ugc nofollow noopener noreferrer"` on external links), and responses include `Content-Security-Policy`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, and `Permissions-Policy`.
# Account data

Members can download a JSON export of their profile, posts, bookmarks, reactions, followed threads, and notifications from account settings. Account deletion requires the current password and anonymizes the account while retaining authored posts under a deleted-member identity so existing discussions remain readable. The last administrator cannot delete their account until another administrator exists. Operational retention of email delivery logs and backups should be considered separately when establishing a forum's retention policy.
