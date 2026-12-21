# Engineering Decision Guides

## Overview

The handbook's decision trees, collected in one place. Each links to the chapter with the
reasoning, examples and measurements behind it. They are *recommendations*: defaults that
are right most of the time, not rules.

| Decision | Guide |
|---|---|
| Should this project use Rust? | [Decision matrix](../00-introduction/weaknesses-and-tradeoffs.md) |
| Who owns this data? | [Ownership](#ownership-and-smart-pointers) |
| Which error type? | [Errors](#error-types) |
| Enum, generic or trait object? | [Dispatch](#dispatch) · [patterns chapter](../14-design-patterns/README.md#choosing-between-rust-specific-alternatives) |
| Threads, Rayon or async? | [Concurrency](../08-concurrency/README.md#threads-rayon-or-async) |
| Channels or shared state? Which lock? | [Synchronization](#synchronization-primitives) |
| Which collection? | [Collections](#collections) |
| How to structure the project? | [Project structure](#project-structure) · [templates](../../templates/README.md) |
| Is this `unsafe` justified? | [Unsafe chapter](../11-unsafe-rust/README.md#when-to-use-unsafe) |
| Should I add this dependency? | [Crate selection guide](../../resources/crate-selection-guide.md) |
| Should I optimize this? | [Performance workflow](../10-performance/README.md) |
| Macro or function? | [Macros](../12-macros/README.md) |

## Ownership and smart pointers

```mermaid
flowchart TD
    A["Need access to a value"] --> B{"Only for the duration<br/>of a call?"}
    B -->|Yes| R["Borrow: &T / &mut T"]
    B -->|No| C{"Single owner<br/>at a time?"}
    C -->|Yes| D{"Size unknown at compile time,<br/>recursive, or a trait object?"}
    D -->|No| V["Own it by value (move)"]
    D -->|Yes| BX["Box&lt;T&gt;"]
    C -->|"No: shared"| E{"Shared across threads?"}
    E -->|No| RC["Rc&lt;T&gt;"]
    E -->|Yes| ARC["Arc&lt;T&gt;"]
    RC --> F{"Needs mutation?"}
    ARC --> G{"Needs mutation?"}
    F -->|Yes| RCC["Rc&lt;RefCell&lt;T&gt;&gt; (first consider<br/>restructuring or indices)"]
    G -->|Yes| AM["Arc&lt;Mutex&lt;T&gt;&gt; / Arc&lt;RwLock&lt;T&gt;&gt; / atomics"]
```

Details: [ownership](../05-ownership-borrowing/README.md),
[memory management](../04-memory-management/README.md),
[anti-pattern 5](../16-anti-patterns/README.md#5-fighting-the-borrow-checker-with-rcrefcellt-everywhere).

## Error types

| Situation | Use |
|---|---|
| Library; callers need to react to specific failures | `thiserror` enum, `#[non_exhaustive]`, sources kept |
| Application / binary top level | `anyhow::Result` with `.context(..)`; map to exit codes in `main` |
| A value may simply be absent (not an error) | `Option<T>` |
| A bug: an invariant was broken | `panic!` / `expect("why it can't happen")` |
| Crossing a trust boundary (HTTP, CLI output) | Map to a *public* error; log internal details ([error handling](../06-error-handling/README.md)) |
| One-off script or test | `Box<dyn Error>` / `anyhow` |

## Dispatch

| Question | Answer → |
|---|---|
| Is the set of variants closed and owned by you? | `enum` + `match` (exhaustive; measured faster than `dyn` for mixed data in [benchmarks](../10-performance/benchmarks.md#static-vs-dynamic-vs-enum-dispatch)) |
| Is the concrete type known at each call site? | Generic `T: Trait` (inlined; more code generated) |
| Heterogeneous collection or plugins from other crates? | `Box<dyn Trait>` / `&dyn Trait` |
| Behaviour is a one-off function? | Closure `impl Fn(..)` |

## Synchronization primitives

| Need | Use | Notes |
|---|---|---|
| Hand data to another thread or task | Bounded channel (`sync_channel`, `tokio::sync::mpsc`) | Ownership moves; backpressure built in |
| One value, read by many, set once | `OnceLock` / `LazyLock` | No lock after initialization |
| Immutable shared data | `Arc<T>` | No lock at all ([anti-pattern 35](../16-anti-patterns/README.md#35-arcmutext-for-read-only-shared-data)) |
| Shared mutable state, short critical sections | `std::sync::Mutex` | Fine in async code if never held across `.await` |
| Mostly reads, occasional writes | `RwLock` | Measure: under write contention it can be slower than `Mutex` |
| Lock held across `.await` | `tokio::sync::Mutex` | Slower; prefer restructuring |
| A counter, flag or gauge | Atomics (`Relaxed` for statistics; `Release`/`Acquire` to publish data) | [Loom-checked examples](../08-concurrency/README.md) |
| Waiting for a condition | `Condvar` with `wait_while` / `tokio::sync::Notify` | |
| State owned by one task, accessed by many | Actor (task + bounded mailbox) | [actor.rs](../../examples/async-patterns/src/actor.rs) |
| Broadcast latest value / all events | `tokio::sync::watch` / `broadcast` | |

## Collections

| Need | Use |
|---|---|
| Ordered sequence, push/pop at the end | `Vec<T>` (the default; use it unless measured otherwise) |
| Queue, push/pop at both ends | `VecDeque<T>` |
| Lookup by key, order irrelevant | `HashMap<K, V>` (DoS-resistant hashing by default) |
| Lookup by key, sorted iteration or range queries | `BTreeMap<K, V>` |
| Membership tests | `HashSet` / `BTreeSet` (a `Vec` scan can win for a handful of items: measure) |
| Priority queue | `BinaryHeap<T>` (`Reverse` for a min-heap) |
| Fixed size known at compile time | `[T; N]` |
| Small, usually-tiny vectors | `Vec` first; `smallvec`/`arrayvec` only after profiling shows allocation cost |
| Linked list | Almost never: `Vec`/`VecDeque` are faster due to cache locality |

## Project structure

| Project | Start with |
|---|---|
| Reusable crate | [`library-template`](../../templates/library-template) |
| CLI tool | [`cli-template`](../../templates/cli-template) |
| Several crates (lib + bins) | [`workspace-template`](../../templates/workspace-template) |
| HTTP API | [`api-template`](../../templates/api-template) |
| Deployed container service | [`microservice-template`](../../templates/microservice-template) |
| Substantial business rules | [`clean-architecture-template`](../../templates/clean-architecture-template) |
| Browser module | [`wasm-template`](../../templates/wasm-template) |
| Microcontroller firmware | [`embedded-template`](../../templates/embedded-template) |
| Desktop GUI | [`desktop-template`](../../templates/desktop-template) |

Reasoning and layouts by size: [Architecture](../13-architecture/README.md).

## Sync or async for a new service?

```mermaid
flowchart TD
    A["New program doing I/O"] --> B{"Many concurrent connections<br/>(hundreds+) or many timers?"}
    B -->|Yes| ASYNC["async (Tokio)"]
    B -->|No| C{"Is the ecosystem you need async-only?<br/>(axum, tonic, most DB drivers)"}
    C -->|Yes| ASYNC
    C -->|No| D{"CPU-bound work?"}
    D -->|Yes| RAYON["threads / Rayon"]
    D -->|No| SYNC["Plain blocking code<br/>(simplest to write, debug and test)"]
```

Async is not automatically faster; see [async](../09-async-programming/README.md).

## Official References

- Rust API Guidelines: <https://rust-lang.github.io/api-guidelines/>
- `std::collections` module docs ("When should you use which collection?"): <https://doc.rust-lang.org/std/collections/index.html>
- Tokio, "When not to use Tokio": <https://tokio.rs/tokio/tutorial>
