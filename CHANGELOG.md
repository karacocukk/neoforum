# Changelog

NeoForum release notes are recorded here. Versioned releases are tagged `vMAJOR.MINOR.PATCH`; release assets include checksums.

## Unreleased

### Security

- Reject common and context-specific passwords with server-side guessability scoring.
- Keep reset and email-verification tokens out of request paths by carrying them in URL fragments and submitting them in POST bodies.
- Add secure cookie prefixes in HTTPS mode, no-store headers for sensitive responses, and a RustSec dependency audit in CI.

### Scope and operations

- Define the 1.0 core scope; defer source-specific importers and API/extension infrastructure until a concrete use case is selected.
- Align the roadmap, security policy, ASVS tracker, and release plan with the same scope.
