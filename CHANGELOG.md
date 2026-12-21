# Changelog

All notable changes to this repository are documented here
([Keep a Changelog](https://keepachangelog.com/en/1.1.0/) format).

## [Unreleased]

### Added — Execution 3 (2026-12-13)
- 9 project templates (`templates/`) with `scripts/verify-templates.sh` and a CI job.
- 7 beginner applications: calculator, unit-converter, text-analyzer, json-query,
  file-organizer, contacts, expenses.
- 8 intermediate applications: downloader, notes-client, log-analyzer, bookmarks (SQLite + FTS5),
  ws-chat, config-tool, job-processor, tcp-kv.
- 8 advanced applications with algorithm, complexity, resource, failure-mode and measurement
  documentation: kvdb (log-structured store), reverse-proxy, search-engine (BM25), dataflow
  (ordered parallel pipeline), ttl-cache (sharded LRU, single-flight), scheduler (cron),
  notifier (webhooks, HMAC), metrics-collector (StatsD → Prometheus).
- Production application A, `applications/rest-api`: axum + PostgreSQL 17 (sqlx 0.8), Argon2id,
  hashed opaque tokens, keyset pagination, rate limiting, OpenAPI 3.1, Docker/compose, 16 tests
  via testcontainers, 10 documentation files; `scripts/verify-production.sh` and a CI job (D-026).
- Production application B, `applications/job-queue`: distributed job system on PostgreSQL with
  `SKIP LOCKED` claims, leases fenced by per-claim tokens, reaper, full-jitter retries, dead letters,
  idempotency keys, cancellation, graceful release, metrics; Docker fault-injection verified (D-027).
- Production application C, `applications/dataproc`: streaming, parallel CSV/NDJSON processing with a
  typed schema, derive/filter/aggregate, an order-preserving token window, reject budget, atomic output
  and a record-size guard; benchmarked and profiled (D-028).

- Handbook chapters 17 (testing), 18 (debugging), 19 (security), 20–29 (specialized domains),
  30 (production engineering), 31 (build and deployment), 33 (ecosystem field notes),
  34 (language comparisons), 35 (troubleshooting with tested `compile_fail` snippets),
  the standard library guide and exercise solutions.
- `crates/telemetry` (logging setup, Prometheus histogram), `examples/std-library`,
  `examples/game-loop`, `examples/ml-basics`.
- `FINAL_REPORT.md`.

### Changed — Execution 3
- Workspace MSRV 1.88 → 1.89 so rusqlite can bundle a patched SQLite (RUSTSEC-2026-0459; D-023).
- `deny.toml`: crate-scoped CDLA-Permissive-2.0 exception for `webpki-root-certs` (D-024).
- Docs: 13 architecture, 14 patterns (structural, behavioral), 15 best practices, 16 anti-patterns
  (52 entries), 36 decision guides. `patterns/structural`, `patterns/behavioral`, `examples/hexagonal`.
- `scripts/check-book-links.py` (offline link and anchor check) in CI; `mdbook test` in CI.
- `examples/unsafe-rust` (Miri-checked), `examples/ffi` (C via cc), `examples/macros` +
  `examples/macros-derive`, `examples/traits`, `experiments/allocation-analysis`, a false-sharing benchmark.
- Docs: 07 generics and traits, 10 performance handbook, 11 unsafe, 12 macros, 32 FFI, 04 allocations.
- CI: Miri job.

### Added — Execution 2 (2026-12-13)
- `examples/concurrency` (21 tests + 3 Loom models), `examples/async-internals` (8 tests, std
  only), `examples/async-patterns` (25 tests, Tokio), `benchmarks/` (Criterion; 21 benchmarks).
- Docs: `08-concurrency`, `09-async-programming` (internals, production patterns),
  `10-performance/benchmarks.md` (measured results with environment and assembly analysis).
- CI jobs: Loom model checking and bench compilation. AGENTS.md rules 22–23 (cancel safety,
  paused clock).
- Workspace dependencies: tokio, tokio-util, rayon, criterion, loom.

### Added — Execution 1 (2026-12-12)
- Repository foundation: Cargo workspace (edition 2024, resolver 3), workspace lints, toolchain,
  rustfmt, clippy and cargo-deny policies, `.editorconfig`, `.cargo/config.toml` aliases, CI workflow.
- Tracking documents: MASTER_PLAN, TASKS, PROGRESS, COVERAGE_MATRIX, DECISIONS, VERIFICATION,
  KNOWN_LIMITATIONS. AI agent rules: AGENTS.md, CLAUDE.md.
- Crates: `crates/error-handling`, `examples/beginner`, `examples/intermediate`,
  `experiments/memory-layout`, `patterns/creational`, `patterns/rust-specific`,
  `applications/todo-cli`.
- Docs (mdBook, source in `docs/`): introduction (what Rust is, strengths, weaknesses and decision
  matrix), fundamentals, compilation pipeline (with a measured asm experiment), runtime behaviour,
  type system, memory management (measured layouts), ownership and borrowing (captured compiler
  errors), error handling, design pattern catalog index, documentation template.
- Resources: glossary, cheat sheet, learning roadmap, official references, and a crate selection
  guide with metadata fetched from crates.io.
