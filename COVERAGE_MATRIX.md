# Documentation Coverage Matrix

Legend: ✅ complete and verified · 🟡 partial · ⬜ not started.
"Code" = an executable companion that `cargo test` covers.

| # | Section | Doc | Code | Status | Notes / location |
|---|---|---|---|---|---|
| 00 | Introduction: what is Rust, strengths, weaknesses, decision matrix | ✅ | snippets via `mdbook test` | ✅ | `docs/00-introduction/` |
| 01 | Rust fundamentals | ✅ | `examples/beginner` | ✅ | + std library guide, exercise solutions |
| 02 | Language internals: pipeline, runtime | ✅ | asm experiment (manual, reproducible) | ✅ | Could become a crate under `experiments/compiler-optimizations` |
| 03 | Type system | ✅ | `type_driven.rs`, `dispatch.rs`, `typestate.rs` | ✅ | |
| 04 | Memory management | ✅ | `experiments/memory-layout`, `experiments/allocation-analysis`, `smart_pointers.rs` | ✅ | + allocations.md (exact counts) |
| 05 | Ownership and borrowing | ✅ | `ownership.rs`, `lifetimes.rs` (+ compile_fail) | ✅ | |
| 06 | Error handling | ✅ | `crates/error-handling`, todo-cli | ✅ | |
| 07 | Generics and traits | ✅ | `examples/traits` (+ dispatch/extension/sealed) | ✅ | Assoc types, Iterator done right, GATs, operators, Borrow/Hash contracts, dyn |
| 08 | Concurrency | ✅ | `examples/concurrency` (+ Loom models) | ✅ | Scoped threads, channels, worker pool, Condvar queue, locks, atomics, Rayon |
| 09 | Async | ✅ | `examples/async-internals`, `examples/async-patterns` | ✅ | Internals + executor; production patterns on Tokio |
| 10 | Performance | ✅ | `benchmarks/` (Criterion, incl. false sharing), asm, binary-size measurements | ✅ | Profilers and PGO documented but not run here |
| 11 | Unsafe Rust | ✅ | `examples/unsafe-rust` (Miri-clean) | ✅ | split_at_mut, MiniVec, MaybeUninit, GlobalAlloc |
| 12 | Macros | ✅ | `examples/macros`, `examples/macros-derive` | ✅ | macro_rules! + derive with spanned errors |
| 13 | Architecture | ✅ | `examples/hexagonal` | ✅ | Layouts by size, cross-cutting concerns |
| 14 | Design patterns | ✅ | `patterns/{creational,structural,behavioral,rust-specific}` | ✅ | |
| 15 | Best practices | ✅ | AGENTS.md + tool configs | ✅ | Style guide |
| 16 | Anti-patterns | ✅ | 46 compiled snippets | ✅ | 52 entries |
| 17 | Testing | ✅ | unit, integration, e2e, proptest, compile_fail, Loom, Miri, Tokio paused-time, Testcontainers, in-process servers | ✅ | `docs/17-testing/` |
| 18 | Debugging | ✅ | real sessions from this repo | ✅ | `docs/18-debugging/` |
| 19 | Security | ✅ | `Redacted`, public/internal errors, Argon2id, HMAC, limits in all apps | ✅ | `docs/19-security/` |
| 20–29 | Networking, DBs, web, desktop, embedded, systems, WASM, games, AI, data | ✅ | apps + templates per domain; `examples/game-loop`, `examples/ml-basics` | ✅ | `docs/20-*` … `docs/29-*`; frameworks not used here (Bevy, Tauri, candle, Polars, …) are orientation only |
| 30 | Production engineering | ✅ | `crates/telemetry`, production apps | ✅ | `docs/30-production/` |
| 31 | DevOps | ✅ | `.github/workflows/ci.yml`, Dockerfiles, `release-small` profile | ✅ | `docs/31-devops/` (CI not run remotely) |
| 32 | Interoperability | ✅ | `examples/ffi` (C via cc, both directions) | ✅ | Other languages (PyO3, napi, UniFFI) described, not implemented |
| 33 | Ecosystem | ✅ | — | ✅ | `resources/crate-selection-guide.md` + `docs/33-ecosystem/` field notes |
| 34 | Language comparisons | ✅ | — | ✅ | `docs/34-comparisons/` (properties, no cross-language benchmarks claimed) |
| 35 | Troubleshooting | ✅ | 10 `compile_fail` snippets with codes + fixes, tested by `mdbook test` | ✅ | `docs/35-troubleshooting/` |
| 36 | Reference | ✅ | — | ✅ | Documentation template + decision guides |
| — | Resources: glossary, cheat sheet, roadmap, references | ✅ | — | ✅ | `resources/` |
| — | AI agent rules | ✅ | doctested example | ✅ | AGENTS.md, CLAUDE.md |

## Applications

| Tier | Required | Done |
|---|---|---|
| Beginner | 8 | ✅ 8: todo-cli, calculator, unit-converter, text-analyzer, json-query, file-organizer, contacts, expenses |
| Intermediate | 8 | ✅ 8: downloader, notes-client, log-analyzer, bookmarks (SQLite), ws-chat, config-tool, job-processor, tcp-kv |
| Advanced | 8 | ✅ 8: kvdb, reverse-proxy, search-engine, dataflow, ttl-cache, scheduler, notifier, metrics-collector |
| Production-oriented | 3 | ✅ 3: rest-api (A), job-queue (B), dataproc (C) |

## Templates · Experiments · Benchmarks · Fuzz

| Area | Status |
|---|---|
| Templates (9 requested) | ✅ 9/9, verified by `scripts/verify-templates.sh` (+ CI job) |
| Experiments | 🟡 memory-layout ✅, allocation-analysis ✅, async future sizes ✅, AoS/SoA + false sharing ✅, binary size ✅; others ⬜ |
| Benchmarks (Criterion) | ✅ `benchmarks/` (dispatch, memory, parallel); measured |
| Fuzz targets | ⬜ |
