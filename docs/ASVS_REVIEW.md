# OWASP ASVS 5.0.0 Review

This is NeoForum's internal, requirement-level engineering tracker against the stable [OWASP ASVS 5.0.0 requirements](https://github.com/OWASP/ASVS/blob/v5.0.0_release/5.0/docs_en/OWASP_Application_Security_Verification_Standard_5.0.0_en.csv). It is not an independent penetration test, a certification, or a claim of ASVS conformance. The target is every applicable Level 1 requirement and the selected Level 2 requirements listed below. Code evidence alone does not verify reverse-proxy, mail-provider, browser, or production-host behavior.

## Status meanings

- **Code present; verify locally** — implementation is present, but the listed journey or behavior still needs local test evidence.
- **Deployment evidence needed** — application configuration is present; the installed proxy, TLS endpoint, or host must be inspected before release.
- **Gap** — a known missing requirement or decision.
- **N/A** — the application does not implement the described protocol or capability; the reason is recorded.
- **Verified locally** — code and the named local automated check were exercised. This is not production evidence.

## Applicable Level 1 requirements

| Requirement | Applicability and implementation evidence | Status / next evidence |
| --- | --- | --- |
| V1.2.1 | Server-rendered Askama HTML; templates escape ordinary values. Markdown output is sanitized in `src/markdown.rs`. | Code present; verify locally with output-encoding and Markdown lifecycle tests. |
| V1.2.2 | Redirects, URLs, user website fields, social links, and file URLs are validated/constructed in `src/web`, `src/security.rs`, and `src/markdown.rs`. Reset and verification links carry tokens strictly in URL fragments and submit them in POST bodies; path-style token routes are rejected (`404`). | Verified locally — `authentication_tokens_stay_out_of_paths_and_get_is_read_only`, `validates_node_link_urls`, and `rejects_unsafe_or_malformed_social_links` pass. |
| V1.2.3 | Structured data is serialized with `serde_json`; templates and JavaScript use explicit values. | Code present; verify JSON-LD and user-controlled text tests. |
| V1.2.4 | SQLite statements use bound parameters in `src/db`; dynamically selected SQL fragments are built from fixed internal allowlists. | Code present; verify query construction review and existing DB tests. |
| V1.2.5 | The application does not execute OS commands from request data; operational actions use Rust filesystem and SQLite APIs. | Verified locally — source audit across `src/` confirms zero `std::process::Command` / `Command::new` invocations. |
| V1.3.1 | User posts use Markdown rather than accepted raw HTML; rendered HTML is sanitized with `ammonia`. | Code present; verify Markdown sanitization tests. |
| V1.3.2 | No user-controlled dynamic code execution is intended; browser behavior uses self-hosted JavaScript. | Verified locally — source audit across custom `static/js/*.js` confirms zero `eval`, `new Function`, or `document.write` sinks. |
| V1.5.1 | No XML parser or XML upload/import flow is present. | N/A — NeoForum does not parse XML. |
| V2.1.1 | Input rules are documented in `docs/SECURITY.md`; form constraints are enforced by handlers and DB constraints. | Code present; verify the documented validation matrix matches all security-sensitive forms. |
| V2.2.1 | Usernames, email, passwords, URLs, image data, request bodies, and role/action values are validated at server handlers. | Code present; verify lifecycle and malformed-input tests. |
| V2.2.2 | Validation runs in trusted Rust handlers and database helpers; browser checks are only usability hints. | Code present; verify handlers do not rely on client-side validation. |
| V2.3.1 | Install, login, reset, verification, moderation, and account workflows enforce server-side authorization, expiry, CSRF, and single-use tokens. | Code present; verify state-transition tests. |
| V3.2.1 | Uploads are restricted to PNG/JPEG/WebP signatures and generated filenames; Markdown is sanitized; uploads are served as static files. | Code present; verify MIME and direct-upload URL behavior. |
| V3.2.2 | Client-side text uses DOM text APIs; server-rendered values use Askama escaping. | Verified locally — JS audit confirms all `innerHTML` uses in custom `static/js/*.js` are limited to clearing (`''`), static `'&times;'`, or server-sanitized HTML fragments (`admin.js`, `forum.js`, `thread_editor.js`). |
| V3.3.1 | With `NEOFORUM_COOKIE_SECURE=1`, all cookies carry `Secure` and the `__Secure-` prefix. Plain names are limited to local HTTP development. | Verified on reference deployment (`getneotiler.com/social`, 2026-12-16): `NEOFORUM_COOKIE_SECURE=1` active, `Set-Cookie: __Secure-neoforum_auth_csrf=...; Path=/social; HttpOnly; SameSite=Strict; Secure`. Independent operators must inspect their own host. |
| V3.4.1 | `NEOFORUM_COOKIE_SECURE=1` enables HSTS with `max-age=31536000`; the deployment guide configures HTTPS at Caddy/Nginx. | Verified on reference deployment (`getneotiler.com/social`, 2026-12-16): `strict-transport-security: max-age=31536000; includeSubDomains`, `x-frame-options: DENY`, `referrer-policy: no-referrer`. Independent operators must inspect their own proxy. |
| V3.4.2 | NeoForum does not emit `Access-Control-Allow-Origin` or enable CORS. | N/A — cross-origin browser access is not supported; same-origin policy applies. |
| V3.5.1 | Authenticated state changes require session CSRF tokens; unauthenticated auth flows use double-submit CSRF cookies. | Code present; verify all POST routes and CSRF lifecycle tests. |
| V3.5.2 | NeoForum does not rely on CORS preflight for protection. | N/A — CORS is not enabled. |
| V3.5.3 | State-changing routes use POST; notification reads and unsubscribe confirmation GETs are read-only. | Code present; verify route inventory contains no GET mutation. |
| V4.1.1 | Axum responses, Askama pages, JSON exports, and `ServeDir` resources set response media types. | Code present; verify content types for success, error, JSON, and static responses. |
| V4.4.1 | No WebSocket endpoint exists. | N/A — NeoForum uses ordinary HTTP and HTMX requests. |
| V5.2.1 | Global body cap is 64 KiB; the attachment route raises it to 32 MiB; logos and avatars are limited to 300 KiB decoded; post attachments use the admin per-file limit (default 2048 KiB, 64–20480 KiB); images over 80 megapixels are rejected from the header before any decode. | Code present; `oversized_images_are_rejected_even_without_webp_conversion` covers the decode guard; verify the configured per-file limit boundary. |
| V5.2.2 | Only PNG/JPEG/WebP are accepted; declared MIME and magic bytes must agree; filenames are generated internally; logos, avatars, and attachments are re-encoded to strip EXIF/metadata. | Verified locally — `validates_uploaded_image_magic_bytes_and_rejects_svg` and `uploaded_logo_reencodes_and_strips_trailing_metadata` pass; verify remaining attachment mismatch edge cases as upload options expand. |
| V5.3.1 | Upload directory is served by `ServeDir`; file types are image-only and there is no runtime code interpreter for uploaded files. | Code present; verify deployed static-file behavior and content types. |
| V5.3.2 | Stored upload names are generated from fixed stems and random tokens; submitted filenames are not used as filesystem paths. | Code present; verify upload/path tests. |
| V6.1.1 | Login, registration, install, reset, verification, search, posting, and attachment rate limits are described in `docs/SECURITY.md`. | Code present; verify documentation values against handler configuration. |
| V6.2.1 | User-set passwords require 12–128 UTF-8 bytes, exceeding the 8-character minimum. | Code present; verify all password entry points. |
| V6.2.2 | Members can change their password in `/account/security`. | Code present; verify account lifecycle test. |
| V6.2.3 | Password change requires the current password and a new password; reset is a separate expiring-token flow. | Code present; verify current-password failure and success paths. |
| V6.2.4 | `password_meets_policy` uses zxcvbn's bundled common-password dictionary (30,000 entries) and requires score 3 or higher at install, registration, reset, and password change. | Code present; verify common, contextual, and passphrase cases at each entry point. |
| V6.2.5 | The backend does not require a mix of uppercase, lowercase, digits, or symbols; guessability scoring is used instead. | Verified locally — `password_policy_accepts_64_and_128_byte_passphrases_without_character_rules` passes with lowercase-only passphrases. |
| V6.2.6 | Password inputs use `type=password`; the UI includes an explicit temporary visibility toggle. | Code present; verify install, registration, reset, and change forms. |
| V6.2.7 | No code disables paste or browser password managers; fields have password-manager autocomplete values. | Code present; verify browser behavior on supported browsers. |
| V6.2.8 | The password string is passed unchanged to zxcvbn and Argon2; no trimming, case folding, or truncation is applied. | Verified locally — `passwords_are_stored_unmodified_with_argon2id_default_parameters` confirms leading/trailing spaces and exact case are preserved. |
| V6.3.1 | Authentication rate limits are applied by client IP without account lockout; optional Turnstile protects registration. | Code present; verify rate-limit and enumeration behavior. |
| V6.3.2 | Fresh installs create no default account; the first administrator is explicitly chosen during installation, and `POST /install` returns `404` before processing forms or uploads once an administrator exists (atomic `BEGIN IMMEDIATE` creation). | Verified locally — `post_install_endpoint_is_blocked_and_does_not_write_uploads` and `full_forum_http_lifecycle_works_end_to_end` pass. |
| V6.4.1 | No generated initial password is used. Email verification tokens are random, one-use, and expire after 24 hours; reset tokens are one-use and expire after 30 minutes. | Code present; verify token lifecycle and password policy separation. |
| V6.4.2 | Password hints and knowledge-based recovery questions are not implemented. | Code present; verify auth templates and routes. |
| V7.2.1 | Session tokens are verified against server-side SQLite session state. | Code present; verify login and revocation tests. |
| V7.2.2 | Session tokens are dynamically generated opaque reference tokens, not static secrets. | Code present; verify token-generation call sites. |
| V7.2.3 | Session identifiers use the CSPRNG-backed 64-character alphanumeric token generator. | Code present; verify generator and uniqueness behavior. |
| V7.2.4 | Successful authentication issues a new session and revokes an existing browser session. | Code present; verify login/registration rotation tests. |
| V7.4.1 | Logout deletes backend session state and expires the cookie; session expiry is checked server-side. | Code present; verify logout and expiry tests. |
| V7.4.2 | Bans, account deletion, password reset, and privilege changes revoke affected sessions. | Code present; verify each revocation path. |
| V8.1.1 | Role, node-visibility, posting, and moderation rules are described in `docs/SECURITY.md` and centralized in `src/permissions.rs`. | Code present; verify documentation against permission tests. |
| V8.2.1 | Function-level permissions are enforced in Rust handlers, not only templates. | Code present; verify admin/moderation route tests. |
| V8.2.2 | Data-specific checks protect private nodes, threads, posts, reports, and member actions. | Code present; verify direct-ID and private-node tests. |
| V8.3.1 | Authorization is checked at the trusted handler/database layer; browser controls only reflect access. | Code present; verify direct-route permission tests. |
| V11.3.1 | NeoForum does not encrypt application data with block ciphers. Password hashing and token hashing are tracked under V11.4. | N/A — no application-level block encryption is implemented. |
| V11.3.2 | NeoForum does not implement application-level encryption algorithms or modes. | N/A — transport TLS is configured at the reverse proxy/provider boundary and tracked under V12. |
| V11.4.1 | Passwords use Argon2; one-time tokens and viewer identifiers use SHA-256; randomness uses `rand`'s secure RNG. | Code present; verify algorithm inventory and call sites. |
| V12.1.1 | The application binary does not terminate public TLS; the documented Caddy/Nginx edge is responsible for TLS 1.2/1.3. | Verified on reference deployment (`getneotiler.com/social`, 2026-12-16): `TLSv1.2`, `ECDHE-ECDSA-CHACHA20-POLY1305` via Cloudflare/Nginx edge. Independent operators must verify their own proxy. |
| V12.2.1 | Browser traffic and HTTP-based provider calls are expected to use HTTPS; configured API providers use HTTPS endpoints. | Verified on reference deployment (`getneotiler.com/social`, 2026-12-16): `http://` returns `301` to `https://`; API providers use fixed HTTPS endpoints. Independent operators must verify their own proxy. |
| V12.2.2 | The public HTTPS certificate is supplied by Caddy or the operator's certificate authority. | Verified on reference deployment (`getneotiler.com/social`, 2026-12-16): Let's Encrypt `CN=getneotiler.com` (`YE2`, valid through 2027-02-07, `Verify return code: 0`). Independent operators must verify their own cert chain. |
| V13.4.1 | Docker runtime contains only the binary and `static/`; systemd instructions install the binary and static files, not the repository. | Reference HTTP check (`getneotiler.com/social/.git/HEAD`, 2026-12-16) returns `404` (Axum serves only explicit routes and `static/`). Note: reference host `/opt/neoforum` currently runs from a git checkout; isolating runtime to binary + `static/` remains recommended per `docs/DEPLOYMENT.md`. |
| V14.2.1 | Reset and verification links put tokens strictly in URL fragments; the browser moves the fragment into a POST body and removes it from the address bar. Legacy path-style token redirects (`/reset-password/{token}`, `/verify-email/{token}`) were removed. | Verified locally — `authentication_tokens_stay_out_of_paths_and_get_is_read_only` confirms `404` with no token reflection or consumption on path URLs and full fragment+POST flows. |
| V14.3.1 | Dynamic HTML/JSON and cookie-setting or non-GET responses use `Cache-Control: no-store`; logout expires the session cookie. | Code present; verify local authenticated navigation and back-button behavior in supported browsers. |
| V15.1.1 | Vulnerability remediation windows are defined in `docs/SECURITY.md`. | Code present; review the policy at every dependency release. |
| V15.2.1 | CI runs a RustSec advisory audit on dependency changes. | Code present; verify the workflow's advisory result before release. |
| V15.3.1 | Handlers and template view models return explicit fields; account export is a separate authenticated endpoint. | Code present; verify DTO/response review and account export test. |

## Selected Level 2 requirements

| Requirement | Evidence | Status / next evidence |
| --- | --- | --- |
| V3.3.2 | Session and CSRF cookies use `SameSite=Strict`; the anonymous visitor cookie uses `Lax`. | Code present; verify browser flows and HTTPS cookies. |
| V3.3.4 | Session, visitor, and pre-auth CSRF values are `HttpOnly` and delivered through `Set-Cookie`. | Code present; verify all cookie issuance and clearing paths. |
| V3.4.3 | Global CSP includes `object-src 'none'`, `base-uri 'none'`, explicit source lists, and explicit per-template nonces for JSON-LD scripts (never global HTML string replacement). Inline JavaScript and event-handler attributes (including in the admin layout) were moved to self-hosted scripts and delegated listeners. | Verified locally — `csp_nonce_matches_json_ld_and_script_policy_blocks_inline_code` and `csp_nonce_does_not_leak_into_user_markdown_and_admin_has_no_inline_script` pass. Browser behavior remains to be checked on live deployments. |
| V6.2.9 | Backend allows passwords up to 128 bytes, so at least 64 ASCII characters are permitted. | Verified locally — `password_policy_accepts_64_and_128_byte_passphrases_without_character_rules` passes for 64-byte and 128-byte passphrases and rejects 129 bytes. |
| V7.3.2 | Sessions have an absolute expiry (14 days when remembered; otherwise browser-session cookie with the database expiry policy). | Code present; verify expiry behavior and document the no-remember duration. |
| V11.4.2 | Passwords are hashed with the `argon2` crate's Argon2id default parameters (`v=19`, `m=19456` KiB, `t=2`, `p=1`). | Verified locally — `passwords_are_stored_unmodified_with_argon2id_default_parameters` asserts the `$argon2id$v=19$m=19456,t=2,p=1$` prefix. |
| V14.3.2 | Sensitive HTML/JSON and session-changing responses use `Cache-Control: no-store`. | Code present; verify browser cache behavior. |

## Reviewed as not applicable

The following ASVS areas are not implemented by NeoForum and should stay N/A while that remains true:

- **V1.5.1 XML/XXE:** no XML parser or XML input feature.
- **V3.4.2 / V3.5.2 CORS:** no CORS response headers or preflight-based security.
- **V4.4.1–V4.4.4 WebSocket:** no WebSocket endpoint is implemented; HTTP endpoints use Axum routes. V4.3 GraphQL requirements are Level 2 and not selected for this target.
- **V9.1.1–V9.1.3 and V9.2.1 Self-contained Tokens:** browser sessions and auth links use opaque server-side tokens, not JWT or other self-contained tokens.
- **V10 OAuth/OIDC:** no OAuth/OIDC client, identity provider, or authorization server; this includes the Level 1 authorization-server requirements V10.4.1–V10.4.5.
- **V11.3.1–V11.3.2 application encryption:** no application-level block encryption. Revisit if encrypted fields or archives are introduced.
- **V17 WebRTC:** no TURN, signaling, or media service.

N/A decisions must be revisited if an API, SSO, importer, real-time feature, or new file format adds one of these surfaces.

## Local review log

| Date | Scope | Result |
| --- | --- | --- |
| 2026-12-09 | ASVS 5.0.0 chapter and requirement mapping | Replaced the stale 4.x chapter map with the v5.0.0 requirement IDs. |
| 2026-12-09 | Auth link transport | `cargo test --locked`: `authentication_tokens_stay_out_of_paths_and_get_is_read_only` passed, including legacy redirects, read-only GETs, and POST token submission. |
| 2026-12-09 | Password policy | `cargo test --locked`: `password_policy_rejects_common_and_contextual_passwords_but_allows_passphrases` passed; the shared policy is used by install, registration, reset, and account password change. |
| 2026-12-09 | Local verification | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (50 unit and 10 HTTP lifecycle tests), and `git diff --check` passed. |
| 2026-12-09 | CSP and schema upgrade | `csp_nonce_matches_json_ld_and_script_policy_blocks_inline_code`, `upgrades_schema_v16_to_current_without_losing_users_or_thread_follows`, and `repairs_a_missing_v17_column_even_when_the_migration_is_marked_applied` passed. Latest full-suite result: 52 unit and 10 HTTP lifecycle tests. |
| 2026-12-10 | 1.0.0 local preflight | Format, Clippy, all 52 unit and 10 HTTP lifecycle tests passed; `cargo audit` reported no vulnerabilities and six allowed maintenance/yanked warnings. Docker health and installer endpoints passed; CLI doctor, SQLite backup/restore, full backup/restore with a synthetic upload, and schema v16 to v17 upgrade checks passed. |
| 2026-12-10 | 1.0.1 security update | Updated `lettre` from 0.11.25 to 0.11.26 after RustSec added five advisories for 0.11.25. Format, Clippy, all 52 unit and 10 HTTP lifecycle tests passed; current `cargo audit` reports no vulnerabilities and six allowed maintenance/yanked warnings. |
| 2026-12-11 | 1.0.2 release preflight | Format, Clippy, all 56 unit and 10 HTTP lifecycle tests passed; `cargo audit` reports no vulnerabilities and six allowed maintenance/yanked warnings. Release adds configurable image uploads with WebP conversion and downscaling, short attachment links, the shared reply composer, and per-screen admin settings. |
| 2026-12-11 | Forum-scoped moderation | Format, Clippy, all 56 unit and 11 HTTP lifecycle tests passed. `forum_scoped_moderators_only_see_and_act_on_assigned_forums` verifies scope assignment through Members & Roles, report/trash filtering, thread controls, cross-forum action rejection, session revocation, and audit logging. |
| 2026-12-11 | 1.0.3 release preflight | Format, Clippy, all 56 unit and 13 HTTP lifecycle tests passed; `cargo audit` reports no vulnerabilities and six allowed maintenance/yanked warnings. Release adds forum-scoped moderation plus the moderator-access editor, live admin member search and localized roles, the desktop forum tree and multi-tag editor with schema v19 `thread_tags`, clickable tag pages, and hierarchy-aware breadcrumbs. |
| 2026-12-11 | 1.0.4 release preflight | Format, Clippy, all 56 unit and 14 HTTP lifecycle tests passed. Release adds dedicated category pages with per-forum thread sections and keeps composer-added tags in the thread meta row; the extra HTTP lifecycle test covers the category page that lists child-forum threads without tabs. |
| 2026-12-11 | Attachment resolution guard | `oversized_images_are_rejected_even_without_webp_conversion` passed. The 80 MP guard now reads PNG/JPEG/WebP headers through a fallback parser and runs whether or not WebP conversion is enabled; a header-only 90 MP JPEG is rejected before decoding. Full suite: Format, Clippy, all 57 unit and 14 HTTP lifecycle tests passed. |
| 2026-12-12 | 1.0.5 release preflight | Format, Clippy, all 59 unit and 14 HTTP lifecycle tests passed. Release adds bare-URL autolinking with hover link styling and a native post share with clipboard fallback. |
| 2026-12-12 | 1.0.6 local preflight | Format, Clippy, all 60 unit and 15 HTTP lifecycle tests passed. Release adds the real `/tags` index, tag metadata/color management, the compact Admin Tags editor, and moderator/admin official prefix assignment with audit logging and denial coverage. Local only; production reverse proxy, mail provider, and live deploy evidence remain separate. |
| 2026-12-13 | 1.0.7 security & concurrency hardening | Shipped atomic `POST /install` lock, hardened reverse-proxy IP extraction (`X-Real-IP` / rightmost `X-Forwarded-For`) and bounded rate-limiter buckets, schema v22 case-insensitive ASCII usernames (`idx_users_username_nocase`), explicit per-template CSP nonces with zero admin inline `<script>`, CSRF-protected `POST` live previews, EXIF stripping on uploads, `0600` temp backup permissions, consistent hidden/private content filtering, off-mutex Argon2id (`spawn_blocking` + dummy hash), and FTS5 literal quoting. |
| 2026-12-14 | 1.0.8 solved threads, RSS, and SEO | Shipped schema v23 solved threads (`threads.accepted_post_id`, `POST /posts/{id}/solution`, `QAPage` JSON-LD, auto-clear on hide/delete/purge), `/robots.txt`, `/rss.xml`, per-forum RSS with guest-visibility checks, `ProfilePage` JSON-LD for active public profiles, real local image dimensions, and LCP optimization. |
| 2026-12-16 | 1.0.9 local verification sync | Re-verified `v1.0.9` (`2140d32`, including Guides prefix badge, aligned header pills, and single-line scrolling thread tags): `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, **72 unit and 25 HTTP lifecycle tests passed**, `node --check` passed on all custom `static/js/*.js` files, and `cargo audit --no-fetch` reported 0 vulnerabilities and 6 allowed maintenance/yanked warnings. Local only; production reverse proxy, TLS, mail provider, and live deploy evidence remain separate. |
| 2026-12-16 | 1.0.10 release preflight | Added configurable mail delivery log retention (default 30 days, startup/hourly/write pruning, manual clear with CSRF + audit logs), removed legacy path-style auth token redirects (`V14.2.1` closed), added unit tests for 64/128-byte passphrases (`V6.2.5`, `V6.2.9`), unmodified password storage (`V6.2.8`), and Argon2id parameters (`V11.4.2`), audited zero OS-command/JS-eval sinks (`V1.2.5`, `V1.3.2`, `V3.2.2`), and verified live reference deployment headers/TLS on `getneotiler.com/social` (`V3.3.1`, `V3.4.1`, `V12.1.1`, `V12.2.1`, `V12.2.2`, `V13.4.1`). Format, Clippy, **75 unit and 26 HTTP lifecycle tests (101 total) passed**, locale parity (913 keys), `node --check`, and `cargo audit --no-fetch` (0 vulnerabilities, 6 allowed warnings) passed. |

## Updating this tracker

1. Keep requirement IDs tied to the pinned ASVS 5.0.0 release above.
2. Record the exact code, test, and deployment evidence; a filename alone is not verification.
3. Keep production-only controls open until the live edge configuration is inspected.
4. Mark N/A only with a reason, and revisit it when product scope changes.
5. Do not use this checklist to claim certification or independent assurance.
