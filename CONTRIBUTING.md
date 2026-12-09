# Contributing to NeoForum

Thanks for helping improve NeoForum. Before starting a large feature, open an issue to describe the use case and proposed scope. Import adapters should name their source platform; API and extension work should name the integration consumer.

## Local development

Use a stable Rust toolchain. The app is a single Rust crate and does not need a JavaScript build step.

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

For a local run, use a separate database and uploads directory so development data remains isolated from any deployed service. Set `NEOFORUM_COOKIE_SECURE=1` only when local HTTPS is configured.

## Change expectations

- Keep authorization in trusted handlers and shared policy code; templates only hide unavailable actions.
- Validate user input server-side and parameterize database values.
- Keep English and Turkish locale keys in sync when changing interface text.
- Add or update focused automated coverage for behavior changes.
- Update deployment, security, migration, or backup documentation when an operational assumption changes.
- Do not include production databases, credentials, mail logs, uploaded user content, or private tokens in commits.
- For dependency changes, keep `Cargo.lock` updated and resolve RustSec advisories before merge.

## Pull requests

Describe the user problem, the implementation, and local verification performed. Call out migration impact and any deployment setting changes. CI runs formatting, Clippy, tests, and a RustSec dependency audit.

## Security reports

Do not disclose vulnerabilities in a public issue. Use the private reporting process in [docs/SECURITY.md](docs/SECURITY.md).
