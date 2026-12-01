# Project structure

NeoForum is one Rust package, organized into modules by responsibility. This keeps the single-binary install simple while making the source easier to navigate. Cargo workspaces or multiple crates can be introduced later if parts of the product need independent releases or dependency boundaries.

## Source layout

- `src/main.rs` starts the application and builds the Axum router.
- `src/web/context.rs` owns shared app state, session helpers, locale selection, and response helpers.
- `src/web/forum.rs` owns forum, category, thread, and feed page handlers.
- `src/web/actions.rs` owns posting, reactions, search, and HTMX handlers.
- `src/web/admin.rs` owns installation, account, and administration handlers.
- `src/db.rs` owns SQLite schema setup and persistence queries. It should not own interface wording or locale formatting.
- `src/models.rs` contains data structures shared by persistence and presentation.
- `src/markdown.rs` converts and sanitizes user-authored Markdown.
- `src/permissions.rs` owns the centralized `Actor` role and authorization helpers (admin, moderator, member, guest, banned checks).
- `src/ops.rs` owns verified online SQLite backup (`VACUUM INTO`), restore with automatic rollback copies, and `doctor` diagnostics.
- `src/security.rs` owns HTTP security headers, constant-time token helpers, pre-authentication CSRF cookies, and in-memory sliding-window rate limiting.
- `src/i18n.rs` loads the selected locale and formats language-dependent dates and counts.
- `src/web/forms.rs` contains request query and form payload types.
- `src/web/templates.rs` contains Askama view models, separate from route logic.
- `locales/en.json` and `locales/tr.json` contain user-facing interface copy.
- `templates/` contains the HTML structure; `templates/partials/` contains HTMX fragments.
- `static/` contains browser assets. `docs/` contains the roadmap and project guidance.

## Adding interface text

1. Add a stable `snake_case` key with a complete English value to `locales/en.json`.
2. Add the same key to `locales/tr.json` with a natural Turkish value. Keep key sets and value types in sync.
3. Add the field to `UiText` in `src/i18n.rs` using `String` for text or `Vec<String>` for lists.
4. Use `ui.key_name` in Askama templates. Keep language choice out of template copy; templates should express layout, while locale files supply wording.
5. Put formatting logic that changes with language in `src/i18n.rs`, not in database queries.

The locale files are embedded in the binary at compile time. A changed translation therefore takes effect after rebuilding and restarting NeoForum.

## Working on a change

- Keep a feature's request types, rendering types, persistence, and browser presentation in their existing responsibility areas.
- Prefer a focused module when a responsibility grows; avoid turning `main.rs` into the home for new data types or copy.
- Update the relevant documentation when a user-facing behavior or project boundary changes.
- Before opening a pull request, run `cargo fmt --all`, `cargo check --offline`, and `git diff --check`.
