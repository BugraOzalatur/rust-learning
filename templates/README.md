# Project Templates

Copy a directory, rename the package, and start working. Every template is a **standalone
workspace** (its own `[workspace]` table and `Cargo.lock`), so it builds wherever it is copied and
is not part of the handbook's root workspace. All of them are verified by
[`scripts/verify-templates.sh`](../scripts/verify-templates.sh) (fmt, clippy `-D warnings`,
tests, and target builds).

| Template | For | Key dependencies | Verified beyond tests |
|---|---|---|---|
| [`library-template`](library-template) | Reusable crate | thiserror, optional serde | Example runs |
| [`cli-template`](cli-template) | Command-line tool | clap, anyhow | End-to-end tests run the binary |
| [`workspace-template`](workspace-template) | Multi-crate project | — | E2E test of the binary crate |
| [`api-template`](api-template) | REST API | axum 0.8, tokio, tower-http | Server started, curl'd, SIGTERM → clean shutdown |
| [`microservice-template`](microservice-template) | Containerized service | + request ids, readiness | `docker build` (13.5 MB distroless, non-root), HEALTHCHECK healthy, `docker stop` drains |
| [`clean-architecture-template`](clean-architecture-template) | Rule-heavy application | — (layers as crates) | E2E through CLI + file adapter |
| [`wasm-template`](wasm-template) | Browser/Node module | wasm-bindgen | `.wasm` built (53 KB); called from Node via wasm-bindgen-cli |
| [`embedded-template`](embedded-template) | Cortex-M firmware | cortex-m, cortex-m-rt | ELF built; vector table at flash origin. **Not run on hardware** |
| [`desktop-template`](desktop-template) | Desktop GUI | eframe/egui 0.38 | Window launched on macOS. **Rust ≥ 1.95** |

Shared starting files (rustfmt config, `.gitignore`, lint table, CI workflow) are kept in
[`_shared/`](_shared) and copied into each template, since copied templates must not depend
on files outside themselves.

Choosing: see [Architecture](../docs/13-architecture/README.md) for which structure fits which
project size.
