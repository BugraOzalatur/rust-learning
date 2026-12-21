# Crate Selection Guide

## How to read this guide

- **Verified facts:** the latest stable version, its declared MSRV
  (`rust-version`), its licence and its release date were fetched from the
  crates.io API on **2026-12-12**. "Downloads (90d)" is crates.io's
  `recent_downloads`. "-" means the crate declares no `rust-version`.
- **Editorial notes** are this handbook's recommendations, not facts. Re-check
  activity (open issues, commit history, RustSec advisories) before adopting
  a crate. A recent release date is a *signal* of maintenance, not proof.
- These crates are candidates, not mandatory dependencies. Before adding
  any crate, apply the dependency policy in [`AGENTS.md`](../AGENTS.md)
  and the "Should I add a dependency?" checklist below.

## Async runtime

**Default: Tokio.** Its ecosystem (hyper, axum, tonic, reqwest, sqlx) assumes it. `futures` provides runtime-agnostic traits and combinators. smol is small and simple; its last stable release is older (see date).

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`tokio`](https://crates.io/crates/tokio) | 1.54.2 | 1.85 | MIT | 2026-12-11 | 374,297,815 |
| [`smol`](https://crates.io/crates/smol) | 2.0.2 | 1.63 | Apache-2.0 OR MIT | 2024-09-07 | 9,663,967 |
| [`futures`](https://crates.io/crates/futures) | 0.3.34 | 1.71 | MIT OR Apache-2.0 | 2026-08-11 | 255,045,353 |

## Data parallelism

`par_iter()` for CPU-bound work on collections; work-stealing pool. Don't call it from async tasks without `spawn_blocking`.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`rayon`](https://crates.io/crates/rayon) | 1.12.0 | 1.80 | MIT OR Apache-2.0 | 2026-04-14 | 202,758,398 |

## Web frameworks

**Default: axum.** It is built on tower and hyper, has a macro-light API and reuses the tower middleware ecosystem. Actix Web is mature and fast with its own actor-based runtime model. Rocket has an ergonomic API and a slower release cadence.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`axum`](https://crates.io/crates/axum) | 0.8.9 | 1.80 | MIT | 2026-04-14 | 204,025,605 |
| [`actix-web`](https://crates.io/crates/actix-web) | 4.23.0 | 1.89 | MIT OR Apache-2.0 | 2026-12-12 | 14,909,129 |
| [`rocket`](https://crates.io/crates/rocket) | 0.5.4 | 1.89 | MIT OR Apache-2.0 | 2026-11-19 | 2,258,716 |

## HTTP

`reqwest` for clients. `hyper` is the low-level HTTP implementation under most of the stack; use it directly only when you need that control.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`reqwest`](https://crates.io/crates/reqwest) | 0.13.5 | 1.85.0 | MIT OR Apache-2.0 | 2026-09-08 | 321,133,022 |
| [`hyper`](https://crates.io/crates/hyper) | 1.13.1 | 1.63 | MIT | 2026-12-07 | 348,752,990 |

## Middleware

`Service`/`Layer` abstractions: timeouts, rate limits, tracing, compression, CORS, request IDs.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`tower`](https://crates.io/crates/tower) | 0.5.3 | 1.64.0 | MIT | 2026-01-12 | 297,805,336 |
| [`tower-http`](https://crates.io/crates/tower-http) | 0.7.1 | 1.65 | MIT | 2026-08-31 | 275,028,962 |

## Serialization

The de facto standard. Derive `Serialize`/`Deserialize`; formats are separate crates.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`serde`](https://crates.io/crates/serde) | 1.0.230 | 1.71 | MIT OR Apache-2.0 | 2026-12-08 | 524,275,365 |
| [`serde_json`](https://crates.io/crates/serde_json) | 1.0.157 | 1.71 | MIT OR Apache-2.0 | 2026-12-07 | 529,121,978 |

## Database

`sqlx`: async, raw SQL with optional compile-time query checking. `diesel`: synchronous, type-safe query builder (`diesel-async` exists). `sea-orm`: async ORM built on sqlx. Note the high MSRVs of current sqlx and sea-orm releases (verified below).

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`sqlx`](https://crates.io/crates/sqlx) | 0.9.1 | 1.94.0 | MIT OR Apache-2.0 | 2026-11-18 | 71,019,900 |
| [`diesel`](https://crates.io/crates/diesel) | 2.4.1 | 1.88.0 | MIT OR Apache-2.0 | 2026-12-04 | 14,945,276 |
| [`sea-orm`](https://crates.io/crates/sea-orm) | 2.0.4 | 1.94.0 | MIT OR Apache-2.0 | 2026-09-27 | 7,068,753 |

## CLI

Derive-based argument parsing; used in `applications/todo-cli`.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`clap`](https://crates.io/crates/clap) | 4.6.10 | 1.85 | MIT OR Apache-2.0 | 2026-11-24 | 334,999,032 |

## Error handling

thiserror for library and domain error types, anyhow for application-level propagation. See docs/06-error-handling.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`thiserror`](https://crates.io/crates/thiserror) | 2.0.21 | 1.77 | MIT OR Apache-2.0 | 2026-09-23 | 651,443,909 |
| [`anyhow`](https://crates.io/crates/anyhow) | 1.0.105 | 1.68 | MIT OR Apache-2.0 | 2026-11-23 | 355,579,832 |

## Logging and tracing

`tracing` (structured, span-based) plus `tracing-subscriber`; export to OpenTelemetry through `tracing-opentelemetry`. OpenTelemetry crates are pre-1.0 and change between minor versions.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`tracing`](https://crates.io/crates/tracing) | 0.1.44 | 1.65.0 | MIT | 2025-12-18 | 340,253,446 |
| [`opentelemetry`](https://crates.io/crates/opentelemetry) | 0.33.1 | 1.75.0 | Apache-2.0 | 2026-10-09 | 107,307,647 |

## Configuration

Both layer files, env vars and defaults. figment's last release is from 2024 (see date); check activity before adopting.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`config`](https://crates.io/crates/config) | 0.15.27 | 1.88.0 | MIT OR Apache-2.0 | 2026-09-30 | 26,294,788 |
| [`figment`](https://crates.io/crates/figment) | 0.10.19 | - | MIT OR Apache-2.0 | 2024-05-17 | 15,263,926 |

## Password hashing / TLS

`argon2` (RustCrypto) for password hashing. `rustls` for TLS without OpenSSL. Never implement your own cryptography.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`argon2`](https://crates.io/crates/argon2) | 0.6.0 | 1.85 | MIT OR Apache-2.0 | 2026-08-27 | 39,874,477 |
| [`rustls`](https://crates.io/crates/rustls) | 0.23.49 | 1.71 | Apache-2.0 OR ISC OR MIT | 2026-12-11 | 344,450,283 |

## Desktop GUI

Tauri: webview UI plus Rust backend, the most production-proven for business apps. egui: immediate-mode, great for tools. iced: Elm-style retained mode.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`tauri`](https://crates.io/crates/tauri) | 2.13.0 | 1.92 | Apache-2.0 OR MIT | 2026-11-28 | 23,320,810 |
| [`egui`](https://crates.io/crates/egui) | 0.38.0 | 1.95 | MIT OR Apache-2.0 | 2026-12-01 | 12,934,018 |
| [`iced`](https://crates.io/crates/iced) | 0.14.0 | 1.88 | MIT | 2025-12-07 | 1,074,914 |

## Games

Bevy: data-driven ECS engine, rapid releases with breaking changes. Fyrox: scene-editor-centric; reached 1.0.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`bevy`](https://crates.io/crates/bevy) | 0.20.1 | 1.97.1 | MIT OR Apache-2.0 | 2026-10-28 | 2,511,050 |
| [`fyrox`](https://crates.io/crates/fyrox) | 1.0.1 | 1.87 | MIT | 2026-03-28 | 8,504 |

## WebAssembly / frontend

`wasm-bindgen` (+ `wasm-pack` or `trunk`) for JS interop. Leptos (fine-grained reactivity, SSR), Dioxus (React-like, multi-platform), Yew (component model).

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`wasm-bindgen`](https://crates.io/crates/wasm-bindgen) | 0.2.130 | 1.81 | MIT OR Apache-2.0 | 2026-10-30 | 218,053,535 |
| [`leptos`](https://crates.io/crates/leptos) | 0.8.23 | 1.88 | MIT | 2026-10-31 | 2,405,731 |
| [`yew`](https://crates.io/crates/yew) | 0.23.0 | 1.84.0 | MIT OR Apache-2.0 | 2026-03-10 | 495,737 |
| [`dioxus`](https://crates.io/crates/dioxus) | 0.7.10 | 1.83.0 | MIT OR Apache-2.0 | 2026-07-30 | 1,708,211 |

## Embedded

`embedded-hal` 1.0 traits are the portable driver interface; Embassy provides async executors and HALs for many MCUs.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`embedded-hal`](https://crates.io/crates/embedded-hal) | 1.0.0 | 1.60 | MIT OR Apache-2.0 | 2024-01-09 | 11,521,706 |
| [`embassy-executor`](https://crates.io/crates/embassy-executor) | 0.10.0 | - | MIT OR Apache-2.0 | 2026-03-20 | 1,425,601 |

## AI / ML

Candle (Hugging Face; minimalist inference), Burn (training and inference, multiple backends), `ort` (ONNX Runtime bindings; the latest release is a **release candidate**).

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`candle-core`](https://crates.io/crates/candle-core) | 0.11.1 | - | MIT OR Apache-2.0 | 2026-10-31 | 5,653,870 |
| [`burn`](https://crates.io/crates/burn) | 0.22.1 | 1.95 | MIT OR Apache-2.0 | 2026-10-20 | 1,394,588 |
| [`ort`](https://crates.io/crates/ort) | 2.0.0-rc.15 | 1.92 | MIT OR Apache-2.0 | 2026-10-19 | 12,434,737 |

## Data engineering

Polars: DataFrames. arrow-rs: the columnar memory format. DataFusion: an extensible SQL query engine on Arrow.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`polars`](https://crates.io/crates/polars) | 0.55.2 | - | MIT | 2026-08-06 | 4,354,298 |
| [`arrow`](https://crates.io/crates/arrow) | 60.2.0 | 1.88 | Apache-2.0 | 2026-11-21 | 34,142,657 |
| [`datafusion`](https://crates.io/crates/datafusion) | 56.0.0 | 1.95.0 | Apache-2.0 | 2026-11-24 | 10,155,110 |

## Search

Lucene-like full-text search library.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`tantivy`](https://crates.io/crates/tantivy) | 0.27.0 | 1.88 | MIT | 2026-10-17 | 6,515,915 |

## Testing

Property testing (used in todo-cli), mocking (prefer fakes first), concurrency permutation testing, snapshot testing, temp files and dirs (used in todo-cli).

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`proptest`](https://crates.io/crates/proptest) | 1.12.0 | 1.88 | MIT OR Apache-2.0 | 2026-10-10 | 99,089,549 |
| [`mockall`](https://crates.io/crates/mockall) | 0.15.0 | 1.77.0 | MIT OR Apache-2.0 | 2026-06-28 | 39,426,004 |
| [`loom`](https://crates.io/crates/loom) | 0.7.3 | 1.73 | MIT | 2026-11-08 | 24,872,242 |
| [`insta`](https://crates.io/crates/insta) | 1.49.0 | 1.66.0 | Apache-2.0 | 2026-10-03 | 48,900,808 |
| [`tempfile`](https://crates.io/crates/tempfile) | 3.27.0 | 1.63 | MIT OR Apache-2.0 | 2026-03-11 | 310,803,529 |

## Benchmarking

Statistical benchmarking on stable Rust.

| Crate | Latest stable | MSRV | Licence | Released | Downloads (90d) |
|---|---|---|---|---|---:|
| [`criterion`](https://crates.io/crates/criterion) | 0.8.2 | 1.86 | Apache-2.0 OR MIT | 2026-02-04 | 95,050,439 |

## Should I add a dependency?

1. Can `std` do it in under ~50 lines that you are willing to maintain? Then don't add the crate.
2. Is it widely used (reverse dependencies, downloads) and released recently?
3. Licence compatible with [`deny.toml`](../deny.toml)?
4. MSRV compatible with the workspace `rust-version`?
5. How many transitive dependencies does it add (`cargo tree -e normal -p <crate>`)?
6. Does it contain `unsafe`, and is that justified and audited (`cargo geiger`, `cargo vet`)?
7. Enable only the features you need (`default-features = false`).

## Per-library documentation status

A full per-library page (architecture, strengths, weaknesses, a minimal
runnable example) is **planned** for Phase 8; see `TASKS.md`. Crates already
used and tested in this repository: `thiserror`, `anyhow`, `serde`,
`serde_json`, `clap`, `proptest`, `tempfile`.
