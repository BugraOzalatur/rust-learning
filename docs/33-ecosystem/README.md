# Ecosystem Field Notes: Libraries Used in This Repository

## How this page differs from the crate selection guide

[`resources/crate-selection-guide.md`](../../resources/crate-selection-guide.md) compares candidate
crates per category with verified metadata (version, MSRV, license, downloads). This page is the
other half: **one entry per library this repository actually depends on**, with what it was used
for, where, and the problems found while using it. Every pitfall listed was hit or checked here;
nothing is copied from hearsay. Versions are the ones in the lockfiles on 2026-12-13.

Entry format: *purpose* · *used in* · *notes*.

## Async and concurrency

### tokio 1.54.2
- **Purpose:** async runtime, TCP, timers, sync primitives, `spawn_blocking`.
- **Used in:** every async application, `examples/async-patterns`.
- **Notes:** `default-features = false` at the workspace level; each crate enables only the
  features it needs (`rt-multi-thread`, `net`, `time`, …). `#[tokio::test(start_paused = true)]`
  needs the **`test-util`** feature: a missing dev-dependency feature in job-queue caused a
  compile error that looked like a macro problem. The paused clock doesn't control PostgreSQL's
  `now()`, so DB-timed tests use real time with polling ([Testing](../17-testing/README.md)).

### tokio-util 0.7.20
- **Purpose:** `CancellationToken` for cooperative cancellation and shutdown.
- **Used in:** job-queue workers, async-patterns shutdown.
- **Notes:** child tokens give per-job cancellation that a parent shutdown also cancels.

### rayon 1.12.0 · loom 0.7.3
- **rayon:** data parallelism in `examples/concurrency`. `par_bridge` doesn't preserve order, which
  is why dataproc uses its own ordered pipeline instead (dataproc DESIGN_DECISIONS).
- **loom:** model checking of atomics. Compiled only with `--cfg loom`, declared in
  `unexpected_cfgs` so normal builds don't warn. It found the deliberately seeded `Relaxed` bug.

## Web and HTTP

### axum 0.8.9 · tower-http 0.7.1
- **Purpose:** HTTP server, routing, extractors; middleware for timeouts, limits, request ids, tracing.
- **Used in:** rest-api, job-queue API, notifier, ws-chat, reverse-proxy, templates.
- **Notes:** route path parameters use `{id}` syntax in 0.8 (`:id` in older versions). **A body over
  the limit surfaces as a `JsonRejection`**, so mapping every rejection to 400 hides the 413. That was
  a real bug in rest-api, fixed by checking the rejection's status:

```rust,ignore
// applications/rest-api/src/routes/mod.rs
if e.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
    ApiError::PayloadTooLarge
} else {
    ApiError::BadRequest(e.body_text())
}
```

### reqwest 0.13.5
- **Purpose:** HTTP client.
- **Used in:** notes-client, downloader, notifier, integration tests.
- **Notes:** used with `default-features = false` and `rustls`, so no OpenSSL is needed. Always set
  connect and total timeouts; there is no total timeout by default.

### tokio-tungstenite 0.29.0
- **Purpose:** WebSocket client for tests (axum's `ws` feature serves the server side).
- **Used in:** ws-chat tests.

## Data and serialization

### serde 1.0.230 · serde_json 1.0.157
- **Purpose:** (de)serialization everywhere.
- **Notes:** `#[serde(deny_unknown_fields)]` on request bodies and specs turns typos and mass
  assignment into errors (rest-api, dataproc specs). `serde_json::Value` for dynamic job payloads.

### csv 1.4.0
- **Purpose:** RFC 4180 CSV reading and writing.
- **Used in:** dataproc.
- **Notes:** `read_byte_record` into a reused or pre-sized `ByteRecord` avoids per-record UTF-8
  validation and allocation. Profiling showed allocator time next to tokenizing until records were
  pre-sized with `ByteRecord::with_capacity`, which gave the 2.7–3× reader speedup (dataproc
  PERFORMANCE.md). `flexible(true)` is needed to report wrong field counts as per-row rejects
  instead of aborting.

### toml 1.2.3
- **Used in:** config-tool (layered configuration with provenance).

## Databases

### sqlx 0.8.6
- **Purpose:** async PostgreSQL with migrations.
- **Used in:** rest-api, job-queue.
- **Notes:** with features `tls-rustls-aws-lc-rs`, `postgres`, `migrate`. Its optional SQLite driver
  declares `links = "sqlite3"`, like rusqlite. Cargo allows only one package per `links` value in a
  resolution, **even for optional dependencies that aren't enabled**. So the PostgreSQL apps live in
  standalone workspaces (DECISIONS.md D-026). sqlx 0.9.1 has been released since; upgrading wasn't
  evaluated here.

### rusqlite 0.44.0 (bundled)
- **Purpose:** synchronous SQLite with a bundled SQLite build.
- **Used in:** bookmarks.
- **Notes:** ≥ 0.41 bundles an SQLite version that fixes RUSTSEC-2026-0459. Its MSRV forced the
  workspace MSRV to 1.89 (DECISIONS.md D-023). Call it via `spawn_blocking` from async code.

### testcontainers-modules 0.15.0
- **Purpose:** PostgreSQL 17 in Docker per test.
- **Used in:** rest-api and job-queue tests.
- **Notes:** enable its `aws-lc-rs` feature so the build doesn't pull in a second crypto library
  (ring). An explicit `SKIP_DOCKER_TESTS=1` opt-out prints that it skipped.

## Security and cryptography

### argon2 0.5.3 (RustCrypto; 0.6.0 has since been released)
- **Purpose:** password hashing (Argon2id defaults: 19 MiB, t = 2, p = 1).
- **Used in:** rest-api.
- **Notes:** ~15–17 ms per hash on the test machine (derived from measured login throughput):
  run it on the blocking pool behind a semaphore, and verify a dummy hash for unknown users.

### aws-lc-rs 1.20.0 · rustls
- **Purpose:** HMAC, SHA-256, secure random numbers; TLS.
- **Used in:** notifier (webhook signatures), rest-api (tokens), TLS for sqlx/reqwest.
- **Notes:** chosen because rustls already compiles it as its default provider, so the build has
  one crypto library. Its API is close to ring's; the switch from ring in notifier was a small
  change. `hmac::verify` compares in constant time. The `webpki-roots`/`webpki-root-certs` data
  carries the CDLA-Permissive-2.0 license, which needed a crate-scoped exception in `deny.toml`.

## Errors, CLI, logging

### thiserror 2.0.21 · anyhow 1.0.105
- **thiserror:** typed error enums in libraries (every crate). **anyhow:** application binaries
  and `main`, where errors are reported rather than matched ([Error handling](../06-error-handling/README.md)).

### clap 4.6.10
- **Purpose:** argument parsing with derive and `env` support.
- **Notes:** the `env` feature lets each flag also come from an environment variable, which is how
  the services read configuration (rest-api `config.rs`).

### tracing 0.1.44 · tracing-subscriber 0.3.23
- **Purpose:** structured logs and spans.
- **Used in:** async applications, `crates/telemetry`.
- **Notes:** in JSON mode, event fields are nested under `"fields"` unless `flatten_event(true)`;
  span fields appear under `"span"` with `with_current_span(true)`, verified by
  `crates/telemetry/tests/logging.rs`. Use `try_init()` in tests, since a global subscriber can only
  be set once per process.

## Testing and benchmarking

### proptest 1.12.0
- **Used in:** ttl-cache, scheduler, kvdb, dataproc. Its MSRV is 1.88. Keep expensive properties at a
  modest case count (`with_cases(48)` in dataproc).

### criterion 0.8.2
- **Used in:** `benchmarks/`. Configured with `default-features = false, features = ["cargo_bench_support"]`
  to avoid plotting dependencies. Benchmarks are compiled in CI but measured only locally.

### tempfile 3.27.0
- **Used in:** tests everywhere, dataproc (`NamedTempFile::new_in` + `persist` for atomic output).
  `new_in` the target directory matters: `persist` is a rename, which is atomic only within one filesystem.

## Platform-specific (standalone workspaces)

| Crate | Used in | Note |
|---|---|---|
| `eframe` 0.38.0 | desktop-template | Requires Rust ≥ 1.95 (newer than the workspace MSRV), hence a standalone workspace |
| `wasm-bindgen` 0.2.130 | wasm-template | The `wasm-bindgen-cli` version must match the library version exactly |
| `cortex-m` 0.7.10, `cortex-m-rt` 0.7.7, `panic-halt` 1.0.0 | embedded-template | Target-only dependencies (`cfg(target_os = "none")`) so host tests build without them |
| `cc` 1.14.0 | examples/ffi | Compiles the C side in `build.rs` |

## Related

- [Crate selection guide](../../resources/crate-selection-guide.md): how to choose, with comparison tables
- [Specialized domains](../20-networking/README.md): libraries per domain, including ones not used here
