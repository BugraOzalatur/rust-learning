# Best Practices and Style Guide

## Overview

This is the style guide that this repository follows and enforces. Where a
rule is enforced by a tool, the tool is named. Rules for AI agents are in
[AGENTS.md](../../AGENTS.md). Things to avoid are in the
[anti-pattern catalog](../16-anti-patterns/README.md).

## Enforced by tools

| Tool | Configuration | Enforced |
|---|---|---|
| rustfmt | [`rustfmt.toml`](../../rustfmt.toml): edition 2024, `max_width = 100`, field-init and `?` shorthand; stable options only | Formatting (`cargo fmt --all -- --check` in CI) |
| Clippy | `[workspace.lints.clippy]` in the root `Cargo.toml`; [`clippy.toml`](../../clippy.toml) allows `unwrap`/`expect`/`dbg!` in tests | `clippy::all`, plus `unwrap_used`, `dbg_macro`, `todo`, `undocumented_unsafe_blocks`, `semicolon_if_nothing_returned`, `redundant_clone`, `needless_pass_by_value`, `manual_let_else`; CI runs with `-D warnings` |
| rustc lints | `[workspace.lints.rust]` | `unsafe_code = "deny"`, `missing_docs`, `unreachable_pub`, `rust_2018_idioms` |
| EditorConfig | [`.editorconfig`](../../.editorconfig) | UTF-8, LF, final newline, 4-space indent (2 for YAML/TOML/JSON) |
| cargo-deny | [`deny.toml`](../../deny.toml) | Licences, advisories, banned and duplicate crates, sources |

Every crate opts in with `[lints] workspace = true`. Lints are suppressed
only with `#[expect(lint, reason = "...")]` at the narrowest scope
(AGENTS.md rule 27).

## Naming (Rust API Guidelines, C-CASE / C-CONV)

| Item | Convention | Example |
|---|---|---|
| Types, traits, enum variants | `UpperCamelCase` | `OrderService`, `Status::Shipped` |
| Functions, methods, modules, variables | `snake_case` | `place_order` |
| Constants, statics | `SCREAMING_SNAKE_CASE` | `MAX_RESPONSE_BYTES` |
| Acronyms | One word | `HttpClient`, not `HTTPClient` |
| Cheap reference-to-reference conversions | `as_` | `as_str()`, `as_bytes()` |
| Expensive or owned conversions | `to_` | `to_string()`, `to_vec()` |
| Consuming conversions | `into_` | `into_inner()`, `into_bytes()` |
| Getters | No `get_` prefix | `fn name(&self) -> &str` |
| Fallible constructors | `try_new`, `parse`, or `TryFrom` | `Sku::parse` |
| Boolean queries | `is_`, `has_`, `can_` | `is_empty()` |
| Iterator producers | `iter`, `iter_mut`, `into_iter` | |

```rust
pub struct Celsius(f64);
impl Celsius {
    pub fn try_new(v: f64) -> Option<Self> { (v >= -273.15).then_some(Self(v)) } // fallible constructor
    pub fn value(&self) -> f64 { self.0 }                                         // getter: no get_
    pub fn into_inner(self) -> f64 { self.0 }                                      // consuming
    pub fn is_freezing(&self) -> bool { self.0 <= 0.0 }                            // boolean query
}
let c = Celsius::try_new(-5.0).expect("valid");
assert!(c.is_freezing() && c.value() == -5.0 && c.into_inner() == -5.0);
```

## Functions and APIs

1. **Accept the most general borrowed type** (`&str`, `&[T]`, `impl AsRef<Path>`). **Return the most specific owned type.**
2. **Take ownership only when you store or consume the value.** Use `impl Into<String>` when you store a string.
3. **Return `Result` for anything that can fail for reasons outside the caller's control.** Panic only on bugs (broken invariants), and document it under `# Panics`.
4. **Use `#[must_use]`** on pure functions and on builders whose result matters.
5. **Prefer enums and newtypes to `bool` and primitive parameters** ([anti-patterns 19–22](../16-anti-patterns/README.md#types-and-api-design)).
6. **Keep the public API small:** `pub(crate)` by default. Use `#[non_exhaustive]` on public enums and structs that may grow.
7. **Implement the common traits** on public types: `Debug` always; `Clone`, `PartialEq`, `Eq`, `Hash`, `Default` and `Ord` when meaningful; `Send` + `Sync` where possible ([traits chapter](../07-generics-traits/README.md)).
8. **Don't add generics or traits without a second implementation or a concrete need** (AGENTS.md rule 14).

## Documentation

- **Every public item has a doc comment** (`missing_docs` warns). The first line is a one-sentence summary.
- **Sections:** `# Errors` (when it returns `Result`), `# Panics` (when it can panic), `# Safety` (on `unsafe fn`, mandatory), `# Examples` (doctests are tests).
- **Module docs** (`//!`) explain *why* the module exists and how its parts fit together.
- **Comments explain why, not what.** `// SAFETY:` comments argue soundness ([unsafe chapter](../11-unsafe-rust/README.md)).
- **Handbook code is included from tested crates** with `ANCHOR` markers (AGENTS.md); inline snippets are compiled by `mdbook test`.

```rust
/// Parses a duration like `"150ms"` or `"2s"`.
///
/// # Errors
/// Returns `None` if the number or the unit is invalid.
///
/// (In a real crate, add an `# Examples` section with a doctest here. It can't be
/// shown nested inside this Markdown snippet.)
pub fn parse_duration(s: &str) -> Option<std::time::Duration> {
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: u64 = num.parse().ok()?;
    match unit {
        "ms" => Some(std::time::Duration::from_millis(n)),
        "s" => Some(std::time::Duration::from_secs(n)),
        _ => None,
    }
}
assert_eq!(parse_duration("150ms"), Some(std::time::Duration::from_millis(150)));
assert_eq!(parse_duration("5h"), None);
```

## Modules and files

- **One concept per module.** The file name matches the concept (`retry.rs`, not `utils.rs`).
- **Use `foo.rs` + `foo/` for modules with submodules** (edition 2018+ style). Don't use `mod.rs` in new code; either works, but be consistent.
- **Order within a file:** module docs → `use` → public types → impls → private helpers → `#[cfg(test)] mod tests`.
- **Imports:** group std, external and crate imports (rustfmt sorts them within groups). Avoid glob imports except `use super::*;` in tests and preludes.
- **Binaries are thin:** `main.rs` parses arguments and configuration, wires dependencies, and maps errors to exit codes. Logic lives in `lib.rs` (see `applications/todo-cli`).

## Errors

- **Libraries:** a `thiserror` enum per module or crate boundary; carry sources (`#[from]`/`#[source]`).
- **Binaries:** `anyhow` (or a top-level enum) with context, mapped to exit codes in `main`.
- **Never `unwrap()` on input, I/O or network data.** `expect("why this can't fail")` is acceptable for invariants.
- **Public messages never contain secrets or internals** ([error handling](../06-error-handling/README.md)).

## Testing

| Kind | Location | Purpose |
|---|---|---|
| Unit | `#[cfg(test)] mod tests` in the same file | Private functions, edge cases |
| Integration | `tests/*.rs` | Public API only, as a user would call it |
| Doctests | `///` examples | Examples that cannot go stale |
| `compile_fail` doctests | Type-level guarantees | Invalid code must stay invalid (D-008) |
| Property tests | `proptest` | Invariants over generated inputs (todo-cli) |
| Model checking | Loom (atomics), Miri (unsafe) | Concurrency and UB |
| Benchmarks | `benchmarks/` (Criterion) | Only with recorded environment (AGENTS.md rule 4) |

Conventions:

- **Test names state the behaviour:** `closing_the_queue_drains_everything`, not `test1`.
- **Every bug fix gets a regression test** (AGENTS.md rule 24).
- **Use real implementations or in-memory fakes** instead of mocking frameworks.
- **Time-dependent async tests use Tokio's paused clock.**

## Dependencies

Before adding a crate, apply the [crate selection checklist](../../resources/crate-selection-guide.md):

- **Is it needed?** Can std or an existing dependency do the job?
- **Health:** is it maintained, and is the licence compatible?
- **Features:** disable default features you don't use.
- **Workspace:** declare versions once in `[workspace.dependencies]`; crates use `dep.workspace = true`.
- **Gate:** `cargo deny check` and `cargo audit` must pass.

## Commits and changes

- **Small, focused changes**, each with tests and documentation updated in the same change.
- **Run the quality gate before pushing** (AGENTS.md). Record what was run in `VERIFICATION.md` for significant changes.
- **Record architectural decisions** in `DECISIONS.md`.

## Official References

- Rust API Guidelines (checklist): <https://rust-lang.github.io/api-guidelines/checklist.html>
- Rust Style Guide: <https://doc.rust-lang.org/style-guide/>
- rustdoc book, "How to write documentation": <https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html>
- Cargo `[lints]` table: <https://doc.rust-lang.org/cargo/reference/manifest.html#the-lints-section>
- Clippy configuration: <https://doc.rust-lang.org/clippy/configuration.html>
