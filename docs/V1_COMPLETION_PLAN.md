# NeoForum 1.0 Completion Plan

Assessment date: 2026-12-09

This document records a repository review and the agreed route to NeoForum 1.0. It is a planning document, not a security certification. Tests are run locally as implementation work is completed; no production changes are in scope.

## Current state

- The roadmap marks Phase 0 complete and most of Phase 1 complete. The existing product already includes accounts, recovery, moderation, per-node visibility and posting permissions, search, notifications, email, uploads, backups, restore, diagnostics, localization, and deployment guidance.
- The source tree is on `main`, package version `0.1.0`, with no uncommitted source changes at review time.
- The latest substantive code change batches thread-view writes and ranks trending discussions by recent activity and distinct participants (`11f44a6`, 2026-12-08). The code includes database, operations, permissions, and HTTP lifecycle tests.
- GitHub Actions already runs formatting, Clippy, and tests. A separate workflow builds a Linux x86_64 binary and publishes a Docker image on `main`; this removes the need to compile the release on the production server. The workflow currently publishes rolling `latest-main` / `latest` artifacts, not a versioned 1.0 release.
- The production database snapshot reviewed separately is schema v17, matching the current source migrations.

## Findings that affect the 1.0 plan

### 1. The ASVS tracker needs to be rebuilt before security verification

`docs/ASVS_REVIEW.md` says its baseline is ASVS 5.0.0, but its chapter names and numbers follow the old layout: for example, it labels V2 as Authentication, V3 as Session Management, V4 as Access Control, V10 as Malicious Code, and V14 as Configuration. In ASVS 5.0.0, Authentication is V6, Session Management V7, Authorization V8, OAuth/OIDC V10, Configuration V13, and Data Protection V14. The 5.0 release reorganized the standard, so the existing applicability rows cannot be verified as written.

Rebuild the tracker against the official stable 5.0.0 requirements. Give each row a requirement ID, applicability rationale, implementation location, evidence or test, and status; assign deployment-only evidence to the operator and code evidence to the maintainers. Choose the verification target explicitly; a practical proposal is every applicable Level 1 requirement plus selected Level 2 requirements for sessions, authorization, account recovery, uploads, and configuration. Do not claim conformance or certification from an internal checklist.

References: [official ASVS releases](https://github.com/OWASP/ASVS/releases), [ASVS 5.0.0 requirements](https://github.com/OWASP/ASVS/tree/v5.0.0_release/5.0), [V7 Session Management](https://github.com/OWASP/ASVS/blob/v5.0.0_release/5.0/en/0x16-V7-Session-Management.md), [V8 Authorization](https://github.com/OWASP/ASVS/blob/v5.0.0_release/5.0/en/0x17-V8-Authorization.md), [V13 Configuration](https://github.com/OWASP/ASVS/blob/v5.0.0_release/5.0/en/0x22-V13-Configuration.md), and [V14 Data Protection](https://github.com/OWASP/ASVS/blob/v5.0.0_release/5.0/en/0x23-V14-Data-Protection.md).

### 2. Several roadmap items are partially implemented or need a scope decision

- **Production configuration:** bind address, database path, uploads directory, base path, HTTPS cookies, trusted proxy, and optional Turnstile are configurable. Email is configured in the admin database settings. Fresh installs intentionally have no demo data. There is no separate seed-mode switch or general `DATA_DIR` setting. Split this checklist item into what exists, what remains, and what is not needed; do not add a seed switch unless a real deployment workflow needs it.
- **Persistence abstraction:** storage is currently a concrete `rusqlite::Connection` behind `Db`. SQLite WAL and single-server limits are documented. A PostgreSQL/Redis backend boundary is not present and should not be added solely to satisfy a future-looking roadmap checkbox.
- **Moderation and locales:** moderators are global, not assigned per forum; the shipped interface locales are English and Turkish. These are real gaps, but the roadmap itself frames them as growth needs. They are not 1.0 blockers unless the launch communities require them.
- **Importer:** no importer or source-to-target mapping exists. The project owner has decided to leave importer work out of 1.0 because each forum platform needs a separate, lengthy adapter. Revisit an importer later only for a named source platform.
- **API and extensions:** there is no versioned external API or extension runtime in the source. `/healthz` and the HTMX endpoints are not a stable integration API. No concrete integration consumer is named in the repository, so the plan defers a stable API, WASM extension host, and package ecosystem until an actual use case exists.
- **Release contract:** package version remains `0.1.0`; security support is described as best-effort for `main` 0.1.x. There is no changelog or issue-template directory. Deployment and contribution notes exist, but supported 1.x versions, compatibility guarantees, and tagged release behavior still need definition.
- **Release checklist:** several entries remain unchecked even where code or automated tests exist. Treat them as evidence gates: verify the journey locally, record the evidence, then update the checklist.

## Proposed 1.0 scope

### Include

- A secure, documented core forum with fresh install, account recovery, authorization, moderation, backups, restore, and supported upgrade behavior.
- A corrected, requirement-level ASVS 5.0.0 review with an explicit target level and evidence for every applicable control.
- A documented supported-version policy, migration policy, release notes, and reproducible tagged Linux/Docker release artifacts.

### Defer unless a concrete launch need changes the scope

- A versioned integration API, extension catalog, one-click package installation, and a general-purpose WASM extension host until a concrete consumer justifies their design.
- Forum importers; reconsider them as separate adapters after a source platform is selected.
- PostgreSQL, Redis, or multi-node storage support; keep SQLite as the documented single-server backend.
- Forum-scoped moderator assignments and extra locales.
- Marketplace, SSO, payment integrations, and Phase 4/5 ecosystem work.

Earlier README and roadmap wording implied that an extension API belonged before 1.0. That conflict has been resolved: the README and roadmap now defer API and extension work until a concrete consumer is identified.

## Work plan and exit criteria

### Work package 0 — Lock the release contract (scope decisions recorded)

1. Importers are out of scope for 1.0; revisit only after a source platform is named.
2. No integration API or extension runtime is required for 1.0 without a concrete consumer; WASM and the package ecosystem are deferred.
3. Use applicable ASVS 5.0.0 Level 1 requirements as the baseline plus selected Level 2 controls; state that this is an internal review, not certification.
4. Reconcile README, SECURITY, ROADMAP, and this release plan to this scope.

**Exit:** one accepted scope with no contradictory pre-1.0 promises.

### Work package 1 — Security and privacy verification

1. Replace the ASVS chapter summary with requirement-level 5.0.0 tracking and reasoned N/A decisions.
2. Review direct-object access and every state-changing route: private nodes, threads and posts, trash, reports, member/admin actions, attachments, and account export/deletion.
3. Verify password reset, email verification, session rotation/revocation/expiry, CSRF, cookies, rate limits, upload validation, security headers, and proxy assumptions using code review plus targeted local HTTP tests.
4. Define retention and erasure behavior for backups, mail delivery logs, moderation reports, and anonymized posts.
5. Check runtime logs for secrets and personal data; document findings and fixes in the tracker.

**Exit:** all applicable target-level controls have evidence, gaps are fixed or explicitly accepted, and no certification claim is made.

### Work package 2 — Installation, upgrades, and release operations

1. Reconcile actual environment variables and admin settings with the production configuration checklist. Decide whether a dedicated data-directory option is needed.
2. Verify a clean installation, admin configuration, backup and restore including uploads, `doctor`, and an upgrade from a supported previous schema on local Linux/Docker.
3. Add migration fixtures for supported old schemas and document forward/rollback behavior. Local fixtures verify the v16-to-v17 upgrade and repair of a missing v17 column even when the migration marker is present. Database rollback is a restore from the pre-upgrade full backup, not a reverse migration.
4. Add SemVer tags and non-overwritable 1.0 release assets/checksums to the existing Linux/Docker build workflow; retain the rolling alpha channel separately.
5. Publish supported versions, security update policy, changelog/release notes, contribution expectations, and issue templates.

**Exit:** a new operator can install, configure, back up, upgrade, recover, and identify which release they run without building on the production host.

### Work package 3 — Deferred integration API and extensions

1. Write actual integration use cases first; define authentication, authorization, pagination, rate limits, versioning, and compatibility behavior.
2. Separate a documented `/api/v1` contract from HTML/HTMX handlers; add request/response schemas and integration tests.
3. If extensions remain in scope, define a small manifest and capability model, one example extension, namespacing, migrations, disable/recovery behavior, and trusted-code warnings.
4. Keep package installation and catalog features out of scope until integrity, provenance, and recovery are defined.

**Exit:** none for 1.0. Reopen this work only when an integration consumer and use case are named.

### Work package 4 — Release candidate sign-off

Run the existing CI locally and in GitHub Actions; exercise the release checklist on a clean Linux container and a staging copy. Record outcomes for fresh install, supported upgrade, auth/account recovery, permissions/moderation, upload handling, full backup/restore, logs, and rollback. Keep production deployment and publication as a separate release decision after every required gate has evidence and the public support forum has an owner and recovery path.

## Current status and remaining gates

Importer and extension/API scope decisions are recorded: both are deferred for 1.0. The ASVS tracker and scope documents have been reconciled, the local authentication/security changes and tagged-release workflow are implemented, and local formatting, Clippy, HTTP lifecycle, and unit checks pass. The changelog, contribution guide, issue templates, and support policy are present.

Before a 1.0 tag, finish the remaining target-level ASVS evidence, exercise the supported upgrade and full restore on a clean Linux/Docker installation, inspect the production HTTPS/proxy settings, and confirm the release version/support commitment. The selected Level 2 CSP implementation is now in place and locally verified. No stable tag, public release, or production deployment has been created as part of this work.
