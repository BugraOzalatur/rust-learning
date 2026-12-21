# Workspace template

A multi-crate Cargo workspace with shared metadata, dependency versions and lints.

```text
Cargo.toml          virtual manifest: [workspace.package], [workspace.dependencies], [workspace.lints]
crates/
  core/             library: domain logic, no I/O
  app/              binary: I/O and wiring; depends on core
```

```bash
cp -r templates/workspace-template ../my-project && cd ../my-project
cargo test --workspace
printf "21.5\n19.0\n" | cargo run -p my-app
```

| Item | Why |
|---|---|
| Virtual manifest + `members = ["crates/*"]` | New crates are picked up automatically |
| `[workspace.package]` | Edition, version, licence defined once |
| `[workspace.dependencies]` (incl. internal path deps) | One version per dependency across the workspace |
| `[workspace.lints]` + `[lints] workspace = true` | Same lint policy everywhere |
| `resolver = "3"` | Rust-version-aware dependency resolution (edition 2024 default) |
| core has no I/O | Dependency direction enforced by `Cargo.toml`, not convention |

When to add a crate: a separately reusable library, a second binary, a heavy optional dependency
you want isolated, or compile-time parallelism. Not for every module.
