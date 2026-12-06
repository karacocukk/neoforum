# OWASP ASVS Review

This is the security review tracker for NeoForum. It uses the stable OWASP ASVS 5.0.0 release as its baseline. It is an engineering checklist, not a certification or independent penetration test. Review each requirement against implementation and runtime evidence before changing its status to **Verified**.

Reference: [OWASP ASVS 5.0.0](https://asvs.owasp.org/), [official downloads](https://asvs.owasp.org/downloads/).

## Status key

- **Implemented, verify** — code exists; requirement still needs a targeted check and evidence.
- **Gap** — known missing behavior or design decision.
- **N/A review** — applicability must be recorded with a reason.
- **Verified** — requirement was checked against current code and suitable runtime evidence; include the evidence below.

## First-pass applicable areas

| ASVS area | NeoForum surface | Status | Evidence / next action |
| --- | --- | --- | --- |
| V2 Authentication | registration, login, password reset, email verification | Implemented, verify | `src/web/auth.rs`, `src/db/users.rs`; verify lockout/rate-limit and reset-token lifecycle behavior. |
| V3 Session Management | server-side sessions, CSRF, cookies | Implemented, verify | `src/web/context.rs`, `src/db/users.rs`; verify rotation, expiry, logout, and cookie behavior in a running deployment. |
| V4 Access Control | `Actor`, private categories, moderation routes | Implemented, verify | `src/permissions.rs`, `src/db/nodes.rs`; review every route and direct-object access path. |
| V5 Validation, Sanitization and Encoding | forms, Markdown, HTML templates | Implemented, verify | `src/security.rs`, `src/markdown.rs`; review all user-controlled output and boundaries. |
| V6 Stored Cryptography | password hashes and token hashes | Implemented, verify | `src/db/users.rs`, `src/security.rs`; confirm algorithm/parameter policy and key handling. |
| V7 Error Handling and Logging | HTTP errors, tracing, moderation audit | Implemented, verify | `src/web/context.rs`, `src/db/moderation.rs`; check secrets and personal data are not logged. |
| V8 Data Protection | profile export, account anonymization, backups | Gap | Define retention/erasure policy for backups, mail logs, reports, and other records tied to a deleted account. |
| V10 Malicious Code | dependencies and client scripts | Implemented, verify | HTMX 2.0.4 is self-hosted in `static/js/htmx.min.js` and `unpkg.com` removed from CSP; continue dependency update reviews. |
| V12 Files and Resources | avatar upload and request limits | Implemented, verify | `src/security.rs`; verify image decoding, storage permissions, and cleanup paths. |
| V13 API and Web Service | Axum routes and HTMX endpoints | Implemented, verify | `src/web/routes.rs`, handlers; review authorization, CSRF, and rate limiting per route. |
| V14 Configuration | environment settings and deployment | Gap | Review production secrets, debug configuration, trusted proxy assumptions, and secure defaults. |

## Review log

| Date | Reviewer | Scope | Result |
| --- | --- | --- | --- |
| 2026-12-04 | NeoForum maintainers | Initial applicability map | Areas and evidence locations recorded; no ASVS conformance claim made. |
| 2026-12-06 | NeoForum maintainers | V10 client script supply chain | Self-hosted `htmx.min.js` v2.0.4 and removed `https://unpkg.com` from CSP `script-src`. |

## Updating this tracker

1. Use the stable ASVS release linked above; record the version when it changes.
2. Track specific requirement IDs from the official spreadsheet or JSON when reviewing a control. Record implementation and runtime evidence, not just file names.
3. Mark requirements N/A only with a short rationale.
4. Keep gaps open until the code and verification evidence are both present.
