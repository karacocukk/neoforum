# Security Policy

## Project status

NeoForum `1.x` is the stable release line, beginning with `1.0.0`. The ASVS tracker is an internal review, not a security certification or independent penetration test. Deployment-specific evidence, such as reverse-proxy TLS settings, remains the operator's responsibility.

## Supported versions

| Version | Support |
| --- | --- |
| `1.0.x` | Current stable line; only the latest patch is supported |
| `main` | Development branch; unreleased changes are not supported release artifacts |

Pre-1.0 (`0.x`) builds are no longer supported. Older major versions receive security fixes only when the project explicitly announces extended support.

## Report a vulnerability

Please do not open a public GitHub issue for a security vulnerability. Report it privately through GitHub's [Security Advisories](https://github.com/karacocukk/neoforum/security) feature.

Include the affected route or component, impact, reproduction steps or a small proof of concept, and relevant configuration such as `NEOFORUM_COOKIE_SECURE` or `NEOFORUM_TRUST_PROXY`. We aim to acknowledge a report within 72 hours and coordinate a fix before public disclosure.

## Dependency remediation policy

Review RustSec advisories and dependency updates during dependency changes, at least monthly, and before each release. CI audits the locked Rust dependency graph with RustSec. Use the following response targets, adjusted for exploitability and actual exposure:

| Severity | Assess and plan | Fix or mitigate |
| --- | --- | --- |
| Critical or actively exploited | Within 24 hours | Release a fix or mitigation within 72 hours |
| High | Within 2 business days | Within 7 calendar days |
| Moderate | Within 5 business days | Within 30 calendar days |
| Low | At the next monthly dependency review | Within 90 calendar days |

If a target cannot be met, record the advisory, impact, mitigation, owner, and a dated follow-up decision. Do not suppress a RustSec finding without documenting why the affected code is unreachable or the risk is otherwise controlled.

## Input and business rules

Security-sensitive validation is enforced on the server. Browser validation is for usability only.

| Input | Server-side rule |
| --- | --- |
| Usernames | 3–32 ASCII letters/digits, `_`, or `-` (starting with an ASCII letter/digit); case-insensitive uniqueness is enforced by SQLite (`COLLATE NOCASE`). |
| Email | Must pass the application email validator; account recovery uses a uniform response to avoid account enumeration. |
| Passwords | 12–128 UTF-8 bytes, unchanged before hashing, with zxcvbn score 3 or higher and username/email context at account creation (username context on password reset/change). No character-class composition rule is imposed. |
| Website and social URLs | Website fields require HTTPS; configured links are restricted to HTTP or HTTPS. Logo URLs are local `/static/` paths or HTTPS. |
| User images | PNG, JPEG, or WebP only; declared MIME and file signature must agree; generated filenames; re-encoded to strip EXIF and embedded metadata. Logos and avatars are limited to 300 KiB decoded; post attachments use the configured per-file limit (default 2048 KB, 64–20480 KB) and images over 80 megapixels are rejected before decoding. SVG is rejected. |
| Request bodies | 64 KiB global default, with explicit larger caps on live preview (`128 KiB`), email-template (`256 KiB`), profile/settings/install image forms (`512 KiB`), and attachment uploads (`32 MiB`); decoded image size is checked separately. |
| Forum content | Title, post, reply, search, and URL lengths are bounded in server handlers; Markdown is sanitized before HTML rendering. |

Review the limits alongside `src/web/forms.rs`, `src/web/auth.rs`, `src/web/account.rs`, `src/security.rs`, and `src/web/routes.rs` when adding a new input surface.

## Authentication abuse controls

The in-memory sliding-window limiter uses the client IP and returns `429` with `Retry-After`. It does not lock accounts, so an attacker cannot block a member by repeatedly targeting that account. Current limits include:

- Install, login, admin login, and registration share 10 requests per 5 minutes per IP.
- Password reset requests allow 5 per 15 minutes per IP; reset submissions and email-verification submissions allow 10 per 15 minutes per IP.
- Posting allows 12 per 5 minutes per IP; attachments allow 20 per 5 minutes per IP.
- Reactions allow 45 per minute per IP; search allows 60 per minute per IP.
- Verification-email resend allows 3 per 15 minutes per user and IP.
- Account email change and account deletion allow 5 per 15 minutes per user and IP; password change allows 10 per 15 minutes per user and IP.

Limits are process-local with a bounded bucket cap and reset when the server restarts. Behind a reverse proxy, set `NEOFORUM_TRUST_PROXY=1` only when that proxy overwrites forwarding headers (`X-Real-IP` is preferred, falling back to the rightmost valid `IpAddr` in `X-Forwarded-For`). Do not expose the application directly when trusting client-supplied forwarding headers.

## Sessions, cookies, and browser protections

- Passwords are hashed with Argon2id. Reset and email-verification tokens are random, single-use, and stored as SHA-256 hashes; reset tokens expire after 30 minutes and verification tokens after 24 hours.
- Sessions use opaque, 64-character random reference tokens stored server-side. They expire after 1 day without “remember me” or 14 days with it, rotate on sign-in/registration, and are revoked on logout, password reset, account deletion, ban, or privilege change.
- When `NEOFORUM_COOKIE_SECURE=1`, cookies carry `Secure` and use the `__Secure-` prefix; all are `HttpOnly`. Session and CSRF cookies use `SameSite=Strict`; the anonymous visitor cookie uses `Lax`. Local HTTP development intentionally omits `Secure` and the prefix.
- Set `NEOFORUM_COOKIE_SECURE=1` behind HTTPS. The app then emits HSTS for one year. The operator's reverse proxy must actually enforce HTTPS and serve a trusted certificate; the application binary does not terminate public TLS.
- Reset and verification email links put opaque tokens in the URL fragment. The browser moves them into a POST body and removes the fragment from the address bar. GET does not consume a verification token, and path-style token routes are not accepted.
- Dynamic HTML/JSON responses, responses that set cookies, and non-GET/HEAD responses use `Cache-Control: no-store`. `Referrer-Policy: no-referrer` prevents sensitive paths from being sent as referrers.
- Responses include CSP, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, and `Permissions-Policy`. Script sources are allowlisted; JSON-LD tags use explicit per-template nonces (never global HTML string replacement) so user Markdown cannot leak a nonce, and inline JavaScript/event handlers (including in the admin layout) are not allowed by the policy. Inline styles remain allowed for the current HTMX and presentation behavior.
- Authenticated changes require a session CSRF token checked in constant time. Pre-authentication forms use a double-submit `HttpOnly`, `SameSite=Strict` CSRF cookie.

## Authorization and user content

Roles are administrator, moderator, member, and guest. Node view/create/reply rules are `everyone`, `members`, `staff`, `admin`, or `locked`, with inherited visibility restrictions. Function and object authorization is checked in Rust handlers and the `src/permissions.rs` policy; hidden forms are not treated as authorization.

Posts use Markdown rendered by `pulldown-cmark` and sanitized by `ammonia`; raw user HTML and SVG uploads are not accepted. Image names are generated by the application. Upload paths do not use submitted filenames.

## Data, logs, and retention

- **Authentication secrets:** passwords are Argon2id hashes; session values are server-side references; reset and verification token hashes are stored in SQLite. Never include raw passwords, cookie values, CSRF values, or email action tokens in logs or support reports.
- **Member and forum data:** the SQLite database contains email addresses, profile fields, posts, notifications, moderation reports, and audit events. Account export is available to the authenticated member. Account deletion anonymizes the member but keeps authored discussion content readable.
- **Email logs:** delivery logs can contain recipient addresses, provider outcomes, and diagnostic text. NeoForum enforces both a 100-entry cap and a configurable automatic retention window (default **30 days**, configurable under **Admin → Email & Templates → Delivery Logs** to 7, 14, 30, or 90 days, or count-only), pruning expired rows on write, startup, and hourly background maintenance, plus a CSRF-protected manual clear action with audit logging. Operators should still restrict admin access and include backups in their data-retention review.
- **Backups:** database-only backups contain all database records. Full `.tar.gz` backups also contain uploads. Temporary backup archives are restricted to `0600` permissions on Unix. Backups are not encrypted by NeoForum; store them with restricted access and encrypt them using the operator's backup system. Deletion from the live database does not erase older backups; expire backup copies under the operator's retention schedule.
- **Application logs:** tracing output goes to standard output/error. `systemd` deployments normally use the host journal; containers use the container runtime's log store. Operators control access and retention at that layer. Unexpected database errors are logged with context; user-facing responses are generic.

## Deployment guidance

Use the HTTPS reverse-proxy examples in [DEPLOYMENT.md](DEPLOYMENT.md), set `NEOFORUM_COOKIE_SECURE=1`, and keep SQLite and uploads on persistent local storage. Do not expose source-control metadata or the repository in the runtime web root. SQLite is a single-server write backend; run one writer process per database file.

Members can export their profile, posts, bookmarks, reactions, followed threads, and notifications as JSON. Deletion requires the current password, protects the last administrator, and anonymizes authored posts instead of deleting discussion history. Plan retention of mail logs and backups separately from live-account deletion.
