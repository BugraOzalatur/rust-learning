# Progress Log

## Execution 1 (2026-12-12)

**Starting state.** An empty IntelliJ project (`.idea/`, `rust-learning.iml`), no Rust toolchain
on the machine.

**Done.**
- Installed stable Rust 1.100.1 (Homebrew `rustup`), plus mdbook, cargo-deny and cargo-audit (D-012).
- Phase 0 and Phase 1 complete: workspace, configs, CI (not run), tracking docs, AGENTS.md / CLAUDE.md.
- Phase 2/3 core chapters written and verified: 00 introduction (3 pages), 01 fundamentals,
  02 internals (2 pages), 03 type system, 04 memory, 05 ownership, 06 error handling, 14 pattern
  index, 36 template.
- Seven crates, all green: `error-handling`, `beginner-examples`, `intermediate-examples`,
  `memory-layout`, `patterns-creational`, `patterns-rust-specific`, `todo-cli`.
- 93 tests (including 8 compile_fail doctests and 2 proptest properties); clippy `-D warnings`
  clean; `cargo deny` and `cargo audit` clean; mdBook builds; `mdbook test` passes.
- Real measurements captured: type layouts, an iterator-vs-loop assembly comparison, verbatim
  compiler errors, and crates.io metadata for 50 crates.

**Next (Execution 2).** Start at Phase 5 (T-050 → T-053): Criterion bench crate, concurrency
chapter and examples, async chapter with a minimal executor, Tokio production patterns. Update
`[workspace.dependencies]` with versions from `cargo info` (tokio 1.54.2, rayon 1.12.0 and
criterion 0.8.2 were current on 2026-12-12).

**Resume checklist.**
1. `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`
2. Run the gate from AGENTS.md and confirm it is still green.
3. Pick the next TODOs in TASKS.md; update TASKS, PROGRESS, VERIFICATION, COVERAGE_MATRIX and CHANGELOG as you go.

## Execution 2 (2026-12-13)

**Starting state.** Execution 1 checkpoint; gate green (93 tests).

**Done (Phase 5).**
- T-051 ✅ `examples/concurrency` + `docs/08-concurrency`: scoped threads, bounded pipeline,
  worker pool, Condvar queue, lock ordering, poisoning, RwLock, atomics/orderings, CAS, Rayon.
- T-055 ✅ Loom: 3 models; Loom detects the Relaxed-publication bug.
- T-052 ✅ `examples/async-internals` + `docs/09-async-programming/README.md`: hand-written
  futures, a manual state machine equivalent to an `async fn`, `block_on`, a run-queue executor,
  `join`, measured future sizes.
- T-053 ✅ `examples/async-patterns` + `docs/09-async-programming/patterns.md`: bounded
  concurrency, retry with full jitter, token bucket, cancellation safety (demonstrated data loss),
  graceful shutdown with a grace period and abort, actor, concurrent HTTP with timeouts and limits.
- T-050 ✅ `benchmarks/` + `docs/10-performance/benchmarks.md`: 21 measured benchmarks,
  including counter-intuitive results (AoS/SoA for floats, buffer reuse, Rayon on small inputs),
  investigated through the assembly.
- CI: Loom and bench-compile jobs. AGENTS.md: cancel-safety and paused-clock rules.
- 150 tests; clippy, deny and audit clean; mdBook builds and its snippets pass.

**Partially done.** T-054 (performance handbook main page: profiling, flamegraphs, LTO/PGO,
SIMD, binary size) and T-035 (false-sharing experiment).

**Next (Execution 3).** Recommended: Phase 4 remainder.
1. T-043 unsafe chapter + examples with SAFETY comments; install nightly + Miri
   (`rustup toolchain install nightly --component miri`). Do T-034 (counting allocator) at the
   same time, since it needs `unsafe impl GlobalAlloc`.
2. T-044 FFI (C via the `cc` crate; requires a C compiler; macOS has clang).
3. T-042 macros (`macro_rules!` + a small proc-macro crate), T-041 traits deep dive.
4. Finish T-054 (perf handbook) and T-035 (false sharing, using `#[repr(align(128))]` on this M5).

## Execution 3 (2026-12-13)

Request: "bitirelim bu uygulamayi tamamen" (finish the whole thing). That can't be done in one
context, so the remaining phases are being worked through in order, with a checkpoint after each group.

**Done (Phase 4 + the rest of Phase 5).**
- T-043 ✅ `examples/unsafe-rust` + docs/11 (Miri-clean; Miri demonstrated on seeded bugs).
- T-034 ✅ `experiments/allocation-analysis` + docs/04 allocations.md.
- T-044 ✅ `examples/ffi` + docs/32 (C via `cc`, both directions, callbacks, RAII handle).
- T-042 ✅ `examples/macros` + `examples/macros-derive` + docs/12.
- T-041 ✅ `examples/traits` + docs/07.
- T-054 ✅ docs/10 README (measured binary sizes); T-035 ✅ false sharing.
- CI: Miri job. Tests: 202 passed.

**Next.** Phase 6: anti-pattern catalog (T-065, ≥ 50 entries with code), best practices (T-064),
architecture (T-066), structural and behavioral patterns, templates. Then Phase 7 applications.

### Execution 3, checkpoint 2 (2026-12-13)

**Done.**
- Phase 6 complete: T-064 best practices, T-065 anti-patterns (52), T-066 architecture + `examples/hexagonal`,
  structural/behavioral patterns, T-067 all 9 templates (verified; Docker image built and run; wasm called
  from Node; firmware ELF linked), T-068 decision guides.
- T-015 link checker (offline script, in CI). AGENTS.md gate now includes book tests, link check, templates.
- T-071: 7 beginner applications. Bugs found by tests while writing them were all test-expectation
  mistakes or Clippy findings, fixed before recording; no bug was papered over.
- Root gate: fmt, clippy -D warnings, 282 tests passed (1 ignored), doc -D warnings, deny, mdbook
  build+test, link check: all OK.

**Next.** T-072 intermediate apps (8), T-073 advanced apps (8), T-074–T-076 production apps
(axum + PostgreSQL REST API, distributed job system, data processing engine), then T-023 std guide,
Phase 8 domain guides, Phase 9 (testing, security, production, deployment, fuzz), Phase 10 final review.

### Execution 3, checkpoint 3 (2026-12-13): stopped at the usage limit

Done: T-072 part 1 (bookmarks/SQLite, log-analyzer, tcp-kv). 304 tests pass.
**Open blocker:** `cargo deny` advisory RUSTSEC-2026-0459 on libsqlite3-sys (via rusqlite 0.40.2).
Next: resolve the advisory (upgrade rusqlite, probably raising the MSRV to 1.89 + a DECISIONS entry),
then the remaining T-072 apps (downloader, REST client, WebSocket chat, config tool with `toml` 1.2.3,
job processor), then T-073 to T-076 and Phases 8 to 10.

### Execution 3, checkpoint 4 (2026-12-13)

Done: RUSTSEC-2026-0459 resolved (D-023); reqwest/TLS licensing decided (D-024); T-072 complete (8 intermediate apps);
MSRV 1.89 verified with `cargo check`. 330 tests pass; full gate green.

Next: T-073 advanced apps (persistent KV database, reverse proxy, full-text search engine, parallel data
processing engine, TTL cache, task scheduler, event-driven notification service, metrics collector), each
documenting algorithms, complexity, resource use and failure modes. Then T-074–T-076, T-023, Phases 8–10.

### Checkpoint 5: advanced apps, part 1 (T-073 in progress)

Done (each with a README covering algorithm, complexity, resources, failure modes and measurements):
`kvdb` (Bitcask-style log, CRC-32, torn-tail recovery, compaction with atomic rename + dir fsync),
`ttl-cache` (slab LRU, sharding, single-flight with a panic-safe drop guard),
`search-engine` (inverted index, BM25, phrase queries, heap top-k),
`dataflow` (ordered parallel pipeline, token window, fail-fast, panic detection).

Bugs found by tests and fixed, with regression tests: `search(q, usize::MAX)` overflowed `k + 1`
(found by proptest); the single-flight loader stranded waiters when it panicked (now a drop guard).
Measured and documented honestly: `dataflow` is about 700× slower than a plain loop for tiny items
(~2.2 µs per item) until batched; batching with fewer batches than workers made the heavy case slower.

Remaining in T-073: reverse proxy, task scheduler, notification service, metrics collector.

### Checkpoint 6: advanced apps complete (T-073 VERIFIED)

Added `reverse-proxy` (round robin, passive ejection, connect-only retries, streaming, limits),
`scheduler` (heap timer queue, own cron parser checked against Python `datetime`, overlap policies,
paused-clock tests), `notifier` (topic fan-out, per-subscriber queues, retries, dead letters,
HMAC via aws-lc-rs), `metrics-collector` (StatsD ingest, f64-bit histograms with ≤ 3.1 % error,
cardinality limit, Prometheus export). Full gate green: 401 tests, docs, deny, MSRV 1.89.

Corrected along the way: the first draft of the notifier used `ring`, assuming it was already
compiled; `cargo tree` showed it wasn't, so it now uses aws-lc-rs, which is (D-025).

Next: T-074 production REST API (axum + PostgreSQL), T-075 distributed job system, T-076 data
processing engine, then T-023/T-024, Phases 8–10.

### Checkpoint 7: production application A (T-074 VERIFIED)

`applications/rest-api` became a standalone workspace after Cargo refused sqlx + rusqlite in one
lockfile (`links` conflict across optional deps; D-026). Built with auth, authorization, validation,
keyset pagination, rate limiting, observability, probes, graceful shutdown, OpenAPI and Docker;
verified with 16 tests against PostgreSQL in Docker, a compose deployment, and a load run.
`scripts/verify-production.sh` + CI `production` job added.

Next: T-075 distributed job system (production B), T-076 data processing engine (production C),
then T-023/T-024, Phases 8–10.

### Checkpoint 8: production application B (T-075 VERIFIED)

`applications/job-queue`: PostgreSQL-backed job system. The integration tests exposed a fencing
hole (worker-id fencing), fixed with per-claim lease tokens (D-027). Fault injection in Docker
(SIGKILL, graceful stop) behaved as documented; throughput measured. `verify-production.sh` and
CI now cover both standalone apps.

Next: T-076 data processing engine (production C), then T-023/T-024, Phases 8–10.

### Checkpoint 9: production application C (T-076 VERIFIED)

`applications/dataproc` in the root workspace. Measurements showed the CSV path didn't scale; a
`sample` profile pointed at allocator churn in the reader, and pre-sizing records gave 2.7–3×. A
security review found unbounded NDJSON line buffering (fixed with a regression test). All three
production applications are now verified. Full root gate green (419 tests).

Next: T-023 std library guide, T-024 exercise solutions, Phase 8 domain guides, Phase 9 handbooks,
Phase 10 final review.

### Checkpoint 10: Phases 8–10 complete (T-090–T-093, T-023, T-024, T-080, T-081, T-100)

Written and verified this session: testing, debugging, security, production engineering, build
and deployment, troubleshooting, comparisons, ten domain chapters, ecosystem field notes, the
standard library guide and exercise solutions; new crates `telemetry`, `std-library`, `game-loop`,
`ml-basics`. Fuzz targets were run (no crashes) and then removed with cargo-fuzz at the
maintainer's request (T-094 DROPPED). Review of every claim against the code caught a dozen wrong
statements in drafts, including one about stable rustdoc enforcing `compile_fail` error codes
(it doesn't; verified with a negative test). Final gate green on every workspace;
`FINAL_REPORT.md` written.

Remaining open items are listed in FINAL_REPORT.md ("Not verified", "Suggested next steps"); the
main one is running CI on a remote (T-012).

## 2026-12-13: Closed

The maintainer decided remote CI (T-012) and fuzzing (T-094) are out of scope. T-012 is DEFERRED:
the workflow file stays, and every command in it was run locally. The project is closed: Rust code,
docs and the book are complete and verified (see FINAL_REPORT.md).
