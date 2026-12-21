# my-lib (library template)

A reusable starting point for a Rust **library** crate.

## Use it

```bash
cp -r templates/library-template ../my-lib && cd ../my-lib
# rename: package name in Cargo.toml, `my_lib` in tests/examples/docs
cargo test                      # unit + integration + doctests
cargo test --all-features       # includes the optional `serde` feature
cargo run --example basic -- "Some Title"
```

## What's included and why

| Item | Why |
|---|---|
| `[workspace]` in `Cargo.toml` | Standalone: builds wherever it is copied |
| `[lints]` table | `unsafe_code = "forbid"`, `missing_docs`, Clippy `unwrap_used` |
| Private module + `pub use` re-exports | Public API is exactly what `lib.rs` exports |
| Validated newtype + `thiserror` enum marked `#[non_exhaustive]` | Invalid values unrepresentable; new error variants are not breaking |
| Optional `serde` feature (`dep:` syntax) | Users who don't need it don't compile it |
| `try_from`/`into` serde attributes | Deserialization goes through validation |
| Doctest in crate docs, integration test, example | The three kinds of executable documentation |
| `.github/workflows/ci.yml` | fmt, clippy `-D warnings`, tests |

Before publishing: fill in `repository`, `keywords`, `categories`; add LICENSE files; run
`cargo publish --dry-run`; consider `cargo semver-checks` for later releases.
