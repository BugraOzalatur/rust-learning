# Architecture

## Overview

Architecture is the set of decisions that are expensive to change later:
module and crate boundaries, which way dependencies point, where errors
are translated, and where I/O happens. Rust's module privacy, crates and
traits let you **enforce** these decisions, not just draw them.

Code: [`examples/hexagonal`](../../examples/hexagonal/src/lib.rs). It is a
small ports-and-adapters application, and the same use-case tests run
against an in-memory adapter and a file adapter (5 tests).

## Layering by dependency direction

```mermaid
flowchart LR
    subgraph Core["Core (pure, no I/O)"]
      D["domain<br/>types + rules"]
      A["application<br/>use cases"]
      P["ports<br/>(traits the core needs)"]
    end
    IN["Inbound adapters<br/>CLI · HTTP · queue consumer"] --> A
    A --> D
    A --> P
    OUT["Outbound adapters<br/>Postgres · file · HTTP client"] -. implements .-> P
```

The rule: **dependencies point inward.** The domain imports nothing from
the application or adapters. Adapters import the core. The core never
imports an adapter.

### Domain: invariants in types

```rust,ignore
{{#include ../../examples/hexagonal/src/domain.rs:domain}}
```

- Validated newtypes (`Sku`, `Quantity`) mean the rest of the code never re-validates.
- State transitions are methods returning `Result`, and the fields are private, so an order can't be put into an invalid status from outside.
- `restore` is the deliberate escape hatch that lets adapters rebuild already-validated data. Keep it narrow and document it.

### Port and application service

```rust,ignore
{{#include ../../examples/hexagonal/src/application.rs:port}}
```
```rust,ignore
{{#include ../../examples/hexagonal/src/application.rs:service}}
```

- **The port is a trait because there are two real implementations** (AGENTS.md rule 14). With a single database and no second adapter, a concrete repository struct is simpler, and integration tests can run against the real database.
- **The error taxonomy belongs to the use case:** `Domain` → 4xx or exit code 2, `NotFound` → 404, `Storage` → 5xx (log the details, return a generic message). See [error handling](../06-error-handling/README.md).
- **Input arrives unvalidated** (`PlaceOrderInput` holds raw strings) and is parsed into domain types at the boundary: "parse, don't validate".

### Payoff: one test suite, many adapters

[`tests/service.rs`](../../examples/hexagonal/tests/service.rs) runs the
same `exercise` function against `InMemoryRepo` and `FileRepo`, plus
durability checks (reopen and replay) and a corrupt-file check (reported,
not ignored).

## When to use which architecture

| Situation | Recommendation |
|---|---|
| Script or small CLI (< 2k lines) | One crate; `main.rs` + `lib.rs`; modules by feature. Put logic in `lib.rs`, which keeps it testable |
| Library | One crate; minimal public API; `pub(crate)` by default; feature flags for optional dependencies |
| Service with real business rules | Hexagonal core + adapters. Start as modules in one crate; split into crates when compile times or team boundaries demand it |
| Several services or binaries sharing code | Cargo workspace: `crates/domain`, `crates/infra-*`, `bins/*` |
| CRUD API with few rules | Layered: handlers → repository; skip ports, since a pass-through domain layer adds nothing |
| High-throughput data processing | Pipeline/dataflow: stages connected by bounded channels ([concurrency](../08-concurrency/README.md)) |

## Project layouts by size

```text
Small CLI                     Medium service                    Large system (workspace)
───────────────               ─────────────────────             ──────────────────────────────
src/                          src/                              Cargo.toml          [workspace]
  main.rs   (args, exit code)   main.rs  (wiring, config)       crates/
  lib.rs    (logic)             lib.rs                            domain/           no I/O deps
  cli.rs                        domain/   (types, rules)          app/              use cases, ports
  store.rs                      app/      (use cases, ports)      infra-postgres/   adapter
tests/                          adapters/                         infra-http/       adapter
  cli.rs    (e2e)                 http.rs                         api-types/        shared DTOs
                                  postgres.rs                   bins/
                                config.rs                         api/              main: wiring
                              tests/                              worker/
                              migrations/                       xtask/              build automation
```

`applications/todo-cli` follows the small-CLI layout; `examples/hexagonal`
follows the medium-service layout in miniature.

**Why split into crates?** A crate boundary makes the dependency rule
mechanical: `crates/domain` can't use `sqlx` if it isn't in that crate's
`Cargo.toml`. It also lets independent crates compile in parallel.
**Costs:** more manifests, version coordination, and less inlining across
crates unless LTO is enabled.

## Cross-cutting concerns

| Concern | Where it lives |
|---|---|
| Configuration | Parsed **once** in `main` into a typed `Config` struct (validated), then passed down. No global reads of environment variables deep in the code |
| Logging and tracing | `tracing` spans at adapter boundaries and use-case entry points; the domain stays free of logging |
| Errors | Domain enums → use-case enum → mapped once at the edge to HTTP status, exit code or message ([boundary test](../../crates/error-handling/tests/boundary.rs)) |
| Time, randomness, IDs | Passed in as values or small closures ([anti-pattern 23](../16-anti-patterns/README.md#23-traits-with-a-single-implementation-for-mocking)); keeps the core deterministic |
| Transactions | An application-layer concern. The repository exposes a unit-of-work, or the use case takes a transaction handle |
| Concurrency | Adapters and `main` own runtimes and pools; the domain is plain synchronous code (easy to test, and usable from both sync and async) |

## Modular monolith vs microservices

Start with a **modular monolith**: one deployable, with crates or modules
whose dependencies follow the rules above. Split out a service only when
there is a concrete reason: independent scaling, deployment cadence, team
ownership or fault isolation. Each split adds network failure modes,
serialization, versioning and operational cost. Rust's strict module
boundaries make a well-structured monolith unusually easy to split later.

## Architecture Decision Records

Record decisions that are expensive to reverse in `DECISIONS.md` (this
repository has D-001 onwards) with context, decision, alternatives and
consequences. A decision without a record will be re-argued.

## Common Mistakes

| Mistake | Fix |
|---|---|
| A trait per struct "for clean architecture" | Ports only where there are, or will soon be, two implementations |
| The domain depending on `serde`, `sqlx` or `axum` types | DTOs in adapters; map at the boundary |
| `utils`/`common` modules that everything depends on | Put code where it is used; extract only proven shared concepts |
| Business rules in HTTP handlers | Handlers parse input, call a use case and map the result |
| A workspace with 30 crates on day one | Start with modules; split when there is a measured reason |
| Global mutable state for configuration or clients | Construct in `main`, pass explicitly (or one `OnceLock` set at startup) |

## Official References

- The Cargo Book, workspaces: <https://doc.rust-lang.org/cargo/reference/workspaces.html>
- The Rust Book, "Packages, Crates, and Modules": <https://doc.rust-lang.org/book/ch07-00-managing-growing-projects-with-packages-crates-and-modules.html>
- Alistair Cockburn, "Hexagonal Architecture" (2005): <https://alistair.cockburn.us/hexagonal-architecture/>
- Alexis King, "Parse, don't validate" (2019): <https://lexi-lambda.github.io/blog/2019/11/05/parse-don-t-validate/>
- Michael Nygard, "Documenting Architecture Decisions" (2011): <https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions>
