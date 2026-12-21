# Rust Engineering Handbook

A production-oriented Rust knowledge base: how the language works internally, why it is designed
the way it is, and how to build, test, optimize and operate real systems with it. Every code
sample is compiled and tested, invalid code is kept as `compile_fail` tests, and every
measurement records its environment.

> **Status:** all planned chapters (00–36), applications and templates exist and are verified as
> recorded in [VERIFICATION.md](VERIFICATION.md). [FINAL_REPORT.md](FINAL_REPORT.md) summarizes what
> was built, what was measured, and what was *not* verified. Open limitations:
> [KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md).

## Quick start

```bash
# Toolchain: stable Rust (rust-toolchain.toml); edition 2024
cargo test --workspace                          # 436 tests incl. compile_fail doctests (standalone apps: scripts/verify-production.sh)
cargo run -p beginner-examples --example tour   # guided tour of the fundamentals
cargo run -p memory-layout                      # size/align/niche report for your target
cargo run -p todo-cli -- add "learn ownership"  # the first reference application
mdbook build book && open book/build/index.html # the handbook as a searchable book
```

## Read the handbook

| Start here | |
|---|---|
| New to Rust | [What Is Rust?](docs/00-introduction/README.md) → [Fundamentals](docs/01-rust-fundamentals/README.md) → [Ownership](docs/05-ownership-borrowing/README.md) |
| Experienced developer | [Compilation pipeline](docs/02-language-internals/compilation-pipeline.md) · [Runtime](docs/02-language-internals/runtime-behavior.md) · [Memory](docs/04-memory-management/README.md) · [Type system](docs/03-type-system/README.md) |
| Advanced language | [Generics and traits](docs/07-generics-traits/README.md) · [Unsafe](docs/11-unsafe-rust/README.md) · [Macros](docs/12-macros/README.md) · [FFI](docs/32-interoperability/README.md) |
| Concurrency & performance | [Concurrency](docs/08-concurrency/README.md) · [Async internals](docs/09-async-programming/README.md) · [Async patterns](docs/09-async-programming/patterns.md) · [Performance](docs/10-performance/README.md) · [Benchmarks](docs/10-performance/benchmarks.md) |
| Building services | [Error handling](docs/06-error-handling/README.md) · [Design patterns](docs/14-design-patterns/README.md) · [Crate selection](resources/crate-selection-guide.md) · [Ecosystem notes](docs/33-ecosystem/README.md) |
| Production | [Testing](docs/17-testing/README.md) · [Debugging](docs/18-debugging/README.md) · [Security](docs/19-security/README.md) · [Production engineering](docs/30-production/README.md) · [Build and deployment](docs/31-devops/README.md) · [Troubleshooting](docs/35-troubleshooting/README.md) |
| Domains | [Networking](docs/20-networking/README.md) · [Databases](docs/21-databases/README.md) · [Web](docs/22-web/README.md) · [Desktop](docs/23-desktop/README.md) · [Embedded](docs/24-embedded/README.md) · [Systems](docs/25-systems/README.md) · [WASM](docs/26-wasm/README.md) · [Games](docs/27-games/README.md) · [AI/ML](docs/28-ai-ml/README.md) · [Data](docs/29-data/README.md) |
| Deciding on Rust | [Strengths](docs/00-introduction/strengths.md) · [Weaknesses and decision matrix](docs/00-introduction/weaknesses-and-tradeoffs.md) · [Comparisons](docs/34-comparisons/README.md) |
| AI coding agents | [AGENTS.md](AGENTS.md) |

Also: [learning roadmap](resources/learning-roadmap.md) · [glossary](resources/glossary.md) ·
[cheat sheet](resources/cheat-sheet.md) · [official references](resources/official-references.md).

## Repository layout

| Path | Purpose |
|---|---|
| `docs/` | Handbook chapters; also the mdBook source (`book/book.toml`) |
| `examples/beginner`, `examples/intermediate` | Tested code included into the chapters (incl. exercise solutions) |
| `examples/std-library` | Standard library tour: collections, conversions, I/O, sync |
| `examples/game-loop`, `examples/ml-basics` | Engine-free game architecture; ML mechanics in plain Rust |
| `crates/error-handling` | Reusable error classification, public/internal messages, redaction |
| `crates/telemetry` | Structured logging setup and a lock-free Prometheus histogram |
| `patterns/creational`, `patterns/rust-specific` | Design pattern catalog with tests and trade-offs |
| `examples/concurrency` | Threads, channels, locks, atomics (Loom-checked), Rayon |
| `examples/async-internals` | Hand-written futures, state machine, `block_on`, a tiny executor (std only) |
| `examples/async-patterns` | Tokio: bounded concurrency, retry + jitter, rate limit, cancellation, shutdown, actors, HTTP |
| `examples/traits` | Trait design: associated types, Iterator done right, GATs, operators, Borrow/Hash |
| `examples/unsafe-rust` | Sound unsafe abstractions; all tests run under Miri |
| `examples/ffi` | C ↔ Rust: strings, callbacks, opaque handles (C built with `cc`) |
| `examples/macros`, `examples/macros-derive` | `macro_rules!` and a `RedactedDebug` derive |
| `benchmarks/` | Criterion benchmarks; results with environment in docs/10-performance |
| `experiments/memory-layout` | Measured type layouts; asserts only language guarantees |
| `experiments/allocation-analysis` | Exact heap allocation counts of common idioms |
| `applications/` | Beginner: todo-cli, calculator, unit-converter, text-analyzer, json-query, file-organizer, contacts, expenses. Intermediate: downloader, notes-client, log-analyzer, bookmarks (SQLite), ws-chat, config-tool, job-processor, tcp-kv. Advanced: kvdb, reverse-proxy, search-engine, dataflow, ttl-cache, scheduler, notifier, metrics-collector |
| `applications/rest-api` | Production application A: axum + PostgreSQL REST API (standalone workspace; `scripts/verify-production.sh`) |
| `applications/dataproc` | Production application C: streaming, parallel CSV/NDJSON engine (bounded memory, reject budget, atomic output) |
| `applications/job-queue` | Production application B: distributed job system on PostgreSQL (leases, fencing, retries, dead letters; standalone workspace) |
| `templates/` | 9 reusable project templates (library, CLI, workspace, API, microservice, clean architecture, WASM, embedded, desktop); see [templates/README.md](templates/README.md) |
| `resources/` | Glossary, cheat sheet, roadmap, references, crate guide |
| `.github/workflows/ci.yml` | fmt, clippy, tests on 3 OSes, MSRV, docs + book tests + link check, cargo-deny, Loom, Miri, bench compile, templates, production apps (Docker) |

Embedded, WebAssembly, desktop and the PostgreSQL production apps live in isolated workspaces so
the root workspace always builds on stable ([DECISIONS.md](DECISIONS.md), D-003).

## Quality gate

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps
cargo deny check
mdbook build book && mdbook test book
```

Results of the last run, with the environment: [VERIFICATION.md](VERIFICATION.md). Known gaps:
[KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md).

## Contributing and licence

See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md). Licensed under the
[MIT licence](LICENSE).
