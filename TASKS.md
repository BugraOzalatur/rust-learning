# Task Tracker

Statuses: **TODO** · **IN_PROGRESS** · **IMPLEMENTED** (written, not fully validated) ·
**VERIFIED** (the quality gate passed; see VERIFICATION.md) · **BLOCKED**

Dependencies are noted as `← T-xxx`.

## Phase 0: Research and planning
| ID | Task | Status | Notes |
|---|---|---|---|
| T-001 | Inspect repository and tools | VERIFIED | Empty IntelliJ project; no Rust toolchain, so it was installed (D-012) |
| T-002 | MASTER_PLAN, TASKS, PROGRESS, COVERAGE_MATRIX, DECISIONS, VERIFICATION, KNOWN_LIMITATIONS, CHANGELOG | VERIFIED | |
| T-003 | Documentation template | VERIFIED | `docs/36-reference/documentation-template.md` |
| T-004 | Crate metadata snapshot from crates.io | VERIFIED | 50 crates, 2026-12-12 |

## Phase 1: Repository foundation
| ID | Task | Status | Notes |
|---|---|---|---|
| T-010 | Workspace Cargo.toml, toolchain, rustfmt, clippy, deny, editorconfig, gitignore, .cargo/config | VERIFIED | |
| T-011 | mdBook infrastructure (`book/book.toml`, `docs/SUMMARY.md`) | VERIFIED | `src = "../docs"` (D-004) |
| T-012 | CI workflow (fmt, clippy, test matrix, MSRV, docs, deny, loom, miri, bench-compile) | DEFERRED | 2026-12-13: workflow file kept, but running it remotely is out of scope at the user's decision. Every command in it was run locally (see VERIFICATION.md) |
| T-013 | AGENTS.md / CLAUDE.md | VERIFIED | AGENTS.md snippet doctested |
| T-014 | README, LICENSE, CONTRIBUTING, SECURITY, issue templates | VERIFIED | |
| T-015 | Link checker in CI | VERIFIED | `scripts/check-book-links.py` (offline: pages, anchors, repo-relative links), run in the docs CI job; negative-tested. External URLs are not checked |

## Phase 2: Fundamentals
| ID | Task | Status | Notes |
|---|---|---|---|
| T-020 | docs/00 What is Rust, strengths, weaknesses and decision matrix | VERIFIED | Inline snippets pass `mdbook test` |
| T-021 | docs/01 fundamentals + `examples/beginner` | VERIFIED | |
| T-022 | docs/03 type system + `type_driven.rs`, `dispatch.rs` | VERIFIED | |
| T-023 | Standard library guide (std::collections, io, fs, sync, ...) and collection/string decision guides | VERIFIED | `examples/std-library` (collections, convert, io, sync; 5 tests) + `docs/01-rust-fundamentals/std-library.md` with string-type decision table; collection table in decision guides |
| T-024 | Beginner exercise solutions | VERIFIED | `examples/beginner/src/solutions.rs` (3 tested solutions) + `docs/01-rust-fundamentals/solutions.md` |

## Phase 3: Internals, memory, ownership
| ID | Task | Status | Notes |
|---|---|---|---|
| T-030 | docs/02 compilation pipeline (measured asm experiment) | VERIFIED | |
| T-031 | docs/02 runtime behaviour | VERIFIED | |
| T-032 | docs/04 memory management + `experiments/memory-layout` | VERIFIED | |
| T-033 | docs/05 ownership and borrowing + compile_fail doctests | VERIFIED | |
| T-034 | experiments/allocation-analysis (counting global allocator) | VERIFIED | 16 idioms counted exactly; allocator Miri-checked; docs/04 allocations.md |
| T-035 | experiments/cache-locality (AoS vs SoA, false sharing) with Criterion | VERIFIED | In `benchmarks/`: AoS/SoA (+ asm) and false sharing (≈5×; 64 B padding sufficed) |

## Phase 4: Advanced language
| ID | Task | Status | Notes |
|---|---|---|---|
| T-040 | docs/06 error handling + `crates/error-handling` | VERIFIED | |
| T-041 | docs/07 generics and traits (deep dive) | VERIFIED | `examples/traits`, 14 tests |
| T-042 | docs/12 macros (`macro_rules!`, a proc-macro crate) | VERIFIED | `examples/macros` + `examples/macros-derive` (RedactedDebug), 15 tests incl. 3 compile_fail checked for the right error |
| T-043 | docs/11 unsafe Rust + examples with SAFETY comments + Miri | VERIFIED | `examples/unsafe-rust`, 13 tests pass under Miri; Miri shown to catch 3 seeded bugs |
| T-044 | docs/32 FFI (C via `cc`, bindgen/cbindgen discussion) | VERIFIED | `examples/ffi`, 8 tests; `leaks` 0; ASan unavailable (toolchain mismatch) |

## Phase 5: Concurrency and performance
| ID | Task | Status | Notes |
|---|---|---|---|
| T-050 | Add Criterion and a `benchmarks/` crate | VERIFIED | 3 bench files, 21 benchmarks run; results in docs/10-performance/benchmarks.md |
| T-051 | docs/08 concurrency + examples (scoped threads, channels, atomics, Rayon) | VERIFIED | `examples/concurrency`, 21 tests |
| T-052 | docs/09 async internals + minimal educational executor | VERIFIED | `examples/async-internals`, 8 tests, std-only, no unsafe |
| T-053 | Async production examples (bounded pool, rate limit, retry + jitter, timeout, shutdown) | VERIFIED | `examples/async-patterns`, 25 tests (+ actor, cancellation safety, concurrent HTTP) |
| T-054 | docs/10 performance handbook + experiments | VERIFIED | README (profiles with measured binary sizes, profiling, PGO, SIMD, compile time) + benchmarks.md; profilers/PGO described, not run |
| T-055 | Loom tests for a concurrent structure | VERIFIED | 3 Loom models; the Relaxed bug is detected; CI job added (not run) |

## Phase 6: Architecture and best practices
| ID | Task | Status | Notes |
|---|---|---|---|
| T-060 | Creational patterns | VERIFIED | constructor, builder, factory, singleton alternatives |
| T-061 | Rust-specific patterns | VERIFIED | type-state, RAII guard, sealed, extension (+ newtype, dispatch, Cow, zero-copy in examples) |
| T-062 | Structural patterns crate | VERIFIED | adapter, facade, decorator, composite, proxy (7 tests) |
| T-063 | Behavioral patterns crate | VERIFIED | strategy, observer, command+undo, state (circuit breaker), visitor, chain (11 tests); iterator in examples/traits |
| T-064 | docs/15 style guide | VERIFIED | Tool-enforced rules + naming/docs/modules/errors/testing; snippets compiled |
| T-065 | docs/16 anti-pattern catalog (≥ 50, each with bad/good code) | VERIFIED | 52 entries; 45 with compiled code (46 rustdoc tests), 7 link to tested repo code |
| T-066 | docs/13 architecture + project layouts per size | VERIFIED | `examples/hexagonal` (one test suite, two adapters) |
| T-067 | Templates (cli, library, api, workspace, ...) | VERIFIED | All 9 (library, cli, workspace, api, microservice, clean-architecture, wasm, embedded, desktop); `scripts/verify-templates.sh` green; Docker image built and run; wasm called from Node; firmware ELF built (not run on HW) |
| T-068 | Decision guides (docs/36-reference/decision-guides) | VERIFIED | Ownership, errors, dispatch, sync primitives, collections, structure, sync-vs-async; links checked |

## Phase 7: Applications
| ID | Task | Status | Notes |
|---|---|---|---|
| T-070 | todo-cli (beginner) | VERIFIED | unit, e2e and property tests |
| T-071 | Remaining beginner apps (calculator, unit converter, text analyzer, JSON app, file organizer, contacts, expenses) | VERIFIED | 7 crates under `applications/`, each with unit, CLI e2e and (where useful) property tests |
| T-072 | Intermediate apps (8) | VERIFIED | downloader, notes-client (REST), log-analyzer, bookmarks (SQLite), ws-chat, config-tool, job-processor, tcp-kv. RUSTSEC-2026-0459 resolved via rusqlite 0.44 / MSRV 1.89 (D-023) |
| T-073 | Advanced apps (8) | VERIFIED | kvdb, reverse-proxy, search-engine, dataflow, ttl-cache, scheduler, notifier, metrics-collector; each README documents algorithms, complexity, resources, failure modes and measured results. 6 bugs found by tests and fixed with regression tests |
| T-074 | Production REST API (axum + PostgreSQL), plus a simple version and comparison | VERIFIED | `applications/rest-api` (standalone workspace, D-026): auth (Argon2id, hashed opaque tokens), authorization (ownership, admin role), validation, keyset pagination, filtering, rate limiting, request ids, JSON logs, timeouts, probes, graceful shutdown, OpenAPI 3.1 (route-checked), Docker (23 MB distroless, verified with compose). 16 tests against PostgreSQL 17 via testcontainers; all 10 required docs. The "simple version" is `templates/api-template` (in-memory); the comparison is in rest-api/DESIGN_DECISIONS.md |
| T-075 | Distributed job system | VERIFIED | `applications/job-queue` (standalone, D-026/D-027): PostgreSQL `SKIP LOCKED` claims, leases with per-claim fencing tokens, heartbeats, reaper (crash recovery), retries with full-jitter backoff, dead letters + manual retry, idempotency keys, cooperative cancellation, bounded concurrency, graceful release, LISTEN/NOTIFY hints, API + Prometheus metrics. 9 unit + 13 integration tests (16 consecutive passing runs); Docker SIGKILL and graceful-stop experiments; throughput measured; 10 docs incl. delivery semantics |
| T-076 | Data processing engine | VERIFIED | `applications/dataproc` (root workspace): JSON spec → validated plan; CSV/NDJSON streaming; typed schema; derive/filter/aggregate/select; worker threads with an order-preserving token window (bounded memory, backpressure); reject budget + rejects file; atomic output; record-size guard. 18 tests incl. reference implementation and proptest; benchmarks (scaling, RSS) and a `sample` profile that led to a measured 2.7–3× reader speedup; 10 docs |

## Phase 8: Specialized domains
| ID | Task | Status | Notes |
|---|---|---|---|
| T-080 | Web, desktop, game, embedded, WASM, AI, data, systems, networking, interop guides + minimal projects | VERIFIED | `docs/20-networking` … `docs/29-data` (10 chapters; versions from `cargo info`, each crate marked *used here* or orientation). Projects: existing apps/templates per domain + new `examples/game-loop` (fixed timestep, bit-identical at any frame rate) and `examples/ml-basics` (scaler, gradient descent, k-NN), std only, in the root workspace |
| T-081 | Per-library pages in the ecosystem guide | VERIFIED | `docs/33-ecosystem/`: one entry per dependency used in the repo with purpose, location and pitfalls actually hit (axum 413, sqlx `links`, csv pre-sizing, tokio test-util, …); comparison tables stay in `resources/crate-selection-guide.md` |

## Phase 9: Production and security
| ID | Task | Status | Notes |
|---|---|---|---|
| T-090 | docs/17 testing handbook | VERIFIED | `docs/17-testing/`: unit/integration/doctest/compile_fail, proptest (model, oracle), differential tests, paused clock, polling, Testcontainers, Loom, Miri, fuzzing (one-off result), error paths, flakiness; 5 includes from tested files via anchors |
| T-091 | docs/19 security handbook + threat models | VERIFIED | `docs/19-security/`: guarantees vs non-guarantees, threat models of the 3 production apps, input bounds, injection, SSRF (notifier gap documented), Argon2id, constant-time HMAC, secrets, unsafe, supply chain, HashDoS; 5 includes from tested code |
| T-092 | docs/30 production engineering + telemetry crate | VERIFIED | `crates/telemetry` (logging setup JSON/pretty with RUST_LOG filter; lock-free Prometheus histogram; 3 unit + 2 integration tests) and `docs/30-production/` (logs/metrics/traces, request context, health probes, bounded resources, shutdown, idempotency, capacity from measured numbers, SLOs) |
| T-093 | docs/31 build and deployment (Docker, cross-compilation) | VERIFIED | `docs/31-devops/`: reproducibility, profiles (dproc 1 986 536 → 687 104 bytes measured), linking, cross-compilation (verified targets listed; others marked not verified), container pattern, lifecycle, CI (never run remotely, stated), releasing |
| T-094 | Fuzz targets (cargo-fuzz) | DROPPED | 2026-12-13: 5 targets (cron, topic, search query, kvdb recovery, dataproc CSV) were written and each run for 60 s on nightly with no crashes; then the `fuzz/` workspace, cargo-fuzz and its downloaded crates were removed at the user's request. Not reproducible from the repository |

## Phase 10: Final review
| ID | Task | Status | Notes |
|---|---|---|---|
| T-100 | Full gate on all workspaces, link check, final reports | VERIFIED | Root gate (436 tests), MSRV, deny, Loom, Miri, templates, production apps with Docker, book stable + nightly, link check; `FINAL_REPORT.md` |
