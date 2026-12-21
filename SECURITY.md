# Security Policy

## Scope

This repository is an educational handbook. Example applications are **reference
implementations, not hardened products**. Each application's `SECURITY.md` or `README.md`
states its known limitations.

## Reporting a vulnerability

If you find a security issue in example code that readers might copy (for example an
injection flaw, unsafe-code unsoundness or secret leakage), please report it privately to the
maintainers rather than in a public issue, and include a minimal reproduction. Until a contact
address is published, open a public issue that says only that you have a security report and
asks for a private contact. Do not include details.

## Supply chain

- `deny.toml` enforces a licence allow-list, bans unknown registries and git sources, and fails
  on RustSec advisories (`cargo deny check`).
- CI runs `cargo deny check` on every change.
- No secrets in the repository. `.env` is git-ignored; examples use `.env.example`.
