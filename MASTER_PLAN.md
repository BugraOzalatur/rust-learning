# Master Plan

## Goal

A production-oriented Rust engineering knowledge base: documentation explaining *how* and *why*,
backed by executable, tested code, usable by developers and AI coding agents alike.

## Principles

1. **Executable truth.** Every code sample compiles and is tested. Every invalid sample is a
   `compile_fail` test. Every number is measured, with its environment recorded.
2. **Quality over volume.** Coherent, complete modules beat many shallow placeholder files. No
   empty placeholders.
3. **Labelled claims.** Language guarantee vs implementation detail vs nightly vs recommendation.
4. **Incremental and resumable.** Each execution leaves the repository green (the gate passes)
   and the tracking files accurate.

## Architecture

```mermaid
flowchart LR
    subgraph Root["Root workspace (stable, host-portable)"]
      C["crates/* (shared libs)"]
      E["examples/* (per-chapter code)"]
      P["patterns/*"]
      X["experiments/*"]
      A["applications/*"]
    end
    subgraph Isolated["Isolated workspaces (D-003)"]
      EMB["embedded (no_std)"]
      WASM["wasm"]
      NIGHTLY["nightly experiments / fuzz"]
    end
    D["docs/ (mdBook source)"] -- "{{#include :anchor}}" --> E
    D --> P
    D --> X
    D --> C
    A --> C
    B["book/book.toml"] --> D
```

| Directory | Purpose |
|---|---|
| `docs/` | Handbook chapters (mdBook source); numbered sections 00–36 |
| `examples/{beginner,intermediate,...}` | Small tested modules that back the chapters |
| `crates/` | Reusable libraries used by applications (error handling now; telemetry, config, ... later) |
| `patterns/` | Design pattern catalog, one crate per category |
| `experiments/` | Investigations of compiler and runtime behaviour, which print measured facts |
| `applications/` | Complete reference applications with their own docs and tests |
| `templates/` | Copyable project skeletons (planned) |
| `benchmarks/`, `fuzz/`, `tests/` | Criterion benches, fuzz targets, cross-crate tests (planned) |
| `resources/` | Glossary, cheat sheet, roadmap, references, crate guide |
| `book/` | mdBook configuration and build output |

## Phases and status

See `TASKS.md` for task-level status and `COVERAGE_MATRIX.md` for topic coverage.

| Phase | Scope | Status after Execution 3 |
|---|---|---|
| 0 | Research and planning | Done |
| 1 | Foundation (workspace, CI, agent rules, mdBook) | Done (CI not yet executed remotely) |
| 2 | Fundamentals, type system | Done (std library guide, exercise solutions) |
| 3 | Internals, memory, ownership | Done (allocation and cache experiments pending) |
| 4 | Errors ✅, traits deep dive, macros, unsafe, FFI | Done (Execution 3) |
| 5 | Concurrency, async, performance, benchmarks | Done (Executions 2–3) |
| 6 | Patterns, anti-patterns, architecture, templates, decision guides | Done (Execution 3) |
| 7 | Applications | Done: 27 of 27 (3 production-oriented) |
| 8 | Specialized domains | Done (docs/20–29, game-loop, ml-basics, ecosystem notes) |
| 9 | Testing, security, production, deployment | Done (docs/17–19, 30, 31, 35; telemetry crate; fuzzing dropped on request) |
| 10 | Final review | Done 2026-12-13 (FINAL_REPORT.md) |

## Recommended order for the next executions

1. ~~**Execution 2:** Phase 5~~ (done 2026-12-13, except the main performance page T-054).
2. ~~**Execution 3:** Phase 4 remainder~~ (done 2026-12-13, with T-054 and T-035).
3. ~~**Execution 4:** Phase 6~~ (done in Execution 3, 2026-12-13).
4. **Executions 5–7:** Phase 7 applications, production API first (axum + PostgreSQL in Docker).
5. **Executions 8+:** Phases 8–10.
