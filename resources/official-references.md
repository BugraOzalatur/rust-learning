# Official References

The primary sources this handbook relies on. Chapters link to specific sections.

| Source | URL | Use for |
|---|---|---|
| The Rust Programming Language | <https://doc.rust-lang.org/book/> | Language introduction |
| The Rust Reference | <https://doc.rust-lang.org/reference/> | Normative-ish language semantics, layout, UB list |
| Standard library docs | <https://doc.rust-lang.org/std/> | API contracts and documented guarantees |
| The Cargo Book | <https://doc.rust-lang.org/cargo/> | Manifests, profiles, workspaces, resolver |
| The Rustonomicon | <https://doc.rust-lang.org/nomicon/> | Unsafe Rust, variance, drop check |
| Edition Guide | <https://doc.rust-lang.org/edition-guide/> | Edition differences (2024 changes) |
| Rust by Example | <https://doc.rust-lang.org/rust-by-example/> | Short examples |
| rustc book | <https://doc.rust-lang.org/rustc/> | Compiler flags, lints, platform tiers |
| rustc dev guide | <https://rustc-dev-guide.rust-lang.org/> | Compiler internals (implementation details) |
| Rust API Guidelines | <https://rust-lang.github.io/api-guidelines/> | Public API design checklist |
| Clippy lint list | <https://rust-lang.github.io/rust-clippy/> | Lint rationale |
| Error code index | <https://doc.rust-lang.org/error_codes/> | `E0382` and friends |
| RFC book | <https://rust-lang.github.io/rfcs/> | Design rationale |
| Unsafe Code Guidelines | <https://rust-lang.github.io/unsafe-code-guidelines/> | Evolving (non-normative) memory model work |
| Async book | <https://rust-lang.github.io/async-book/> | Async fundamentals |
| docs.rs / crates.io | <https://docs.rs/> · <https://crates.io/> | Third-party crate docs and metadata |
| RustSec advisory DB | <https://rustsec.org/> | Vulnerabilities (used by cargo-audit and cargo-deny) |

## Verification policy

- URLs in chapters were written from knowledge of these sites' structure.
  Crate metadata was fetched live on 2026-12-12. Compiler behaviour was
  checked by running rustc 1.100.1. Deep links into documentation pages
  have **not** been crawled automatically yet; a link checker is planned
  (see `KNOWN_LIMITATIONS.md`).
