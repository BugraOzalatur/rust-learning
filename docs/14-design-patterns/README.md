# Design Pattern Catalog

## Overview

Patterns in this catalog are **implemented and tested code**. Each one is
documented in its module docs with the same structure: problem,
solution, benefits, drawbacks, alternatives, performance, and when to
avoid it. Run them all with
`cargo test -p patterns-creational -p patterns-rust-specific -p patterns-structural -p patterns-behavioral`.

Many classic Gang-of-Four patterns exist to work around missing language
features (sum types, first-class functions, RAII). In Rust they often
collapse into an `enum`, a closure or a `Drop` impl. Don't translate Java
or C# class hierarchies directly.

## Implemented

| Category | Pattern | Implementation | Key idea |
|---|---|---|---|
| Creational | Constructor conventions | [`constructor.rs`](../../patterns/creational/src/constructor.rs) | `new` / `try_new` / `Default` / `TryFrom` |
| Creational | Builder | [`builder.rs`](../../patterns/creational/src/builder.rs) | Consuming builder; `build()` validates and returns `Result` |
| Creational | Factory | [`factory.rs`](../../patterns/creational/src/factory.rs) | A function returning an enum or `Box<dyn Trait>` |
| Creational | Singleton alternatives | [`singleton.rs`](../../patterns/creational/src/singleton.rs) | Explicit passing > `LazyLock` > `OnceLock`; never `static mut` |
| Rust-specific | Type-state | [`typestate.rs`](../../patterns/rust-specific/src/typestate.rs) | Invalid transitions fail to compile (`compile_fail` doctest) |
| Rust-specific | RAII guard | [`raii_guard.rs`](../../patterns/rust-specific/src/raii_guard.rs) | Rollback on `?` and on panic, tested |
| Rust-specific | Sealed trait | [`sealed.rs`](../../patterns/rust-specific/src/sealed.rs) | A private supertrait blocks downstream impls (`compile_fail` doctest) |
| Rust-specific | Extension trait | [`extension.rs`](../../patterns/rust-specific/src/extension.rs) | Methods on foreign types; blanket impls |
| Rust-specific | Newtype / smart constructor | [`type_driven.rs`](../../examples/intermediate/src/type_driven.rs) | Private field plus validating `parse` |
| Rust-specific | Enum vs trait vs generic dispatch | [`dispatch.rs`](../../examples/intermediate/src/dispatch.rs) | The same behaviour in three dispatch styles |
| Rust-specific | Borrowed views / zero-copy parsing | [`lifetimes.rs`](../../examples/intermediate/src/lifetimes.rs) | Tokens borrow from the input |
| Rust-specific | Error conversion at boundaries | [`boundary.rs`](../../crates/error-handling/tests/boundary.rs) | Library enum → `AppError` mapped once |
| Structural | Adapter | [`adapter.rs`](../../patterns/structural/src/adapter.rs) | Implement your trait for a foreign type, or wrap it in a newtype |
| Structural | Facade | [`facade.rs`](../../patterns/structural/src/facade.rs) | Task-level methods with correct ordering and compensation |
| Structural | Decorator | [`decorator.rs`](../../patterns/structural/src/decorator.rs) | Generic `Wrapper<T: Trait>` implementing `Trait`; stacking order matters (tested) |
| Structural | Composite | [`composite.rs`](../../patterns/structural/src/composite.rs) | Recursive enum; iterative traversal for deep, untrusted trees |
| Structural | Proxy | [`proxy.rs`](../../patterns/structural/src/proxy.rs) | Bounded caching proxy (negative results cached too) |
| Behavioral | Strategy | [`strategy.rs`](../../patterns/behavioral/src/strategy.rs) | Enum for closed sets, closure for open ones |
| Behavioral | Observer | [`observer.rs`](../../patterns/behavioral/src/observer.rs) | Callbacks with unsubscribe ids; channels that prune dead receivers |
| Behavioral | Command + undo/redo | [`command.rs`](../../patterns/behavioral/src/command.rs) | Enum commands; inverse computed at apply time; validation before mutation |
| Behavioral | State | [`state.rs`](../../patterns/behavioral/src/state.rs) | Circuit breaker as a pure `(State, Signal) -> State` function |
| Behavioral | Visitor | [`visitor.rs`](../../patterns/behavioral/src/visitor.rs) | `match` for full operations; a trait with default traversal for partial ones |
| Behavioral | Chain of responsibility | [`chain.rs`](../../patterns/behavioral/src/chain.rs) | Middleware pipeline with `Continue`/`Stop` (the shape of tower/axum) |
| Behavioral | Iterator | [`iter.rs`](../../examples/traits/src/iter.rs) | `Iterator` + `ExactSize` + `DoubleEnded` + `Fused` |
| Concurrency | Worker pool, pipeline, actor | [`channels.rs`](../../examples/concurrency/src/channels.rs), [`actor.rs`](../../examples/async-patterns/src/actor.rs) | Bounded queues everywhere |
| Rust-specific | Copy-on-write | [`smart_pointers.rs`](../../examples/intermediate/src/smart_pointers.rs) | `Cow` allocates only when needed |

## Not covered as separate patterns

- **Architectural patterns** (hexagonal, layered, CQRS) are in [Architecture](../13-architecture/README.md).
- **Anti-patterns** are in the [anti-pattern catalog](../16-anti-patterns/README.md).
- Flyweight, prototype and memento: in Rust these reduce to interning (`Arc<str>`), `Clone`, and keeping old values, respectively. They don't warrant separate modules.

## Choosing between Rust-specific alternatives

```mermaid
flowchart TD
    Q["Behaviour varies by kind of thing"] --> C{"Is the set of kinds closed<br/>and owned by you?"}
    C -->|"Yes"| E["enum + match"]
    C -->|"No"| H{"Known at compile time<br/>at each call site?"}
    H -->|"Yes"| G["Generic T: Trait"]
    H -->|"No / heterogeneous list"| D["Box&lt;dyn Trait&gt;"]
    Q2["Object goes through states"] --> S{"Are transitions driven by code paths<br/>(not runtime data)?"}
    S -->|"Yes"| TS["Type-state"]
    S -->|"No"| EN["enum State + match"]
```
