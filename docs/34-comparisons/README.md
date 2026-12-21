# Rust Compared with Other Languages

## How to read this chapter

Comparisons here are about **properties** (what each language guarantees, what it costs), not
benchmark rankings. Speed depends on the program, and this repository has no cross-language
measurements, so none are claimed. The decision matrix for adopting Rust is in
[What Is Rust?](../00-introduction/README.md); this chapter helps people coming from another
language map their knowledge.

## Summary table

| | Rust | C | C++ | Go | Java/Kotlin (JVM) | Python | TypeScript (Node) |
|---|---|---|---|---|---|---|---|
| Memory management | Ownership, compile time | Manual | RAII + manual; smart pointers | Tracing GC | Tracing GC | Ref counting + cycle GC | Tracing GC |
| Memory safety | *Guaranteed* in safe code | No | No (opt-in tools) | Yes (data races possible) | Yes | Yes | Yes |
| Data-race freedom | *Guaranteed* (`Send`/`Sync`) | No | No | No (race detector at runtime) | No (memory model defines races) | GIL hides most (free-threaded builds change this) | Single-threaded event loop; workers share little |
| Null | `Option`, no null references | NULL | nullptr | nil | null (Kotlin: nullable types) | None | null/undefined (strict null checks) |
| Errors | `Result`, `?`; panics for bugs | Return codes, errno | Exceptions or `expected` | `error` values | Exceptions | Exceptions | Exceptions, rejected promises |
| Generics | Monomorphized + trait objects | Macros, `void*` | Templates | Generics (since 1.18) | Erased generics | Duck typing, type hints | Structural types, erased |
| Concurrency | Threads, async/await (library runtimes) | Threads | Threads, coroutines | Goroutines, channels | Threads, virtual threads | Threads (GIL), asyncio, processes | Event loop, async/await |
| Runtime | None beyond libc (or none with `no_std`) | None | Small | Runtime + GC in binary | JVM | Interpreter | V8 |
| Deployment | One native binary | Native binary | Native binary | One static binary | JVM + JARs (or native image) | Interpreter + packages | Node + packages |
| Compile speed | Slow | Fast | Slow | Very fast | Medium | — | Fast (type check) |
| Learning curve | Steep (ownership, lifetimes) | Small language, hard to use safely | Very large language | Gentle | Moderate | Gentle | Gentle |

## From C and C++

What carries over: value semantics, stack vs heap, RAII (`Drop` is a destructor), zero-cost
abstractions, control over layout. What changes:

- **Move by default.** Assignment moves; there is no implicit copy constructor. `Clone` is
  explicit, `Copy` only for plain data.
- **References are checked.** No dangling pointers or iterator invalidation in safe code: the
  borrow checker enforces "many readers or one writer".
- **No inheritance.** Traits plus composition; dynamic dispatch through `dyn Trait`
  ([Generics and traits](../07-generics-traits/README.md)).
- **UB is opt-in.** Only `unsafe` blocks can cause undefined behaviour, and they're greppable.
- **Integration:** call C directly through FFI; replace modules incrementally
  ([Interoperability](../32-interoperability/README.md)).

## From Go

Go and Rust both produce single binaries and suit network services. Differences that matter:

- **GC vs ownership:** no GC pauses or GC tuning in Rust, more upfront design work.
- **Goroutines vs async:** Go's runtime schedules goroutines preemptively and hides async. Rust's
  async is explicit (`.await`), cooperative, and needs a runtime library (Tokio). Blocking inside
  an async task is a bug in Rust ([Async](../09-async-programming/README.md)).
- **Errors:** `if err != nil` becomes `?` with typed errors; the compiler forces handling.
- **Data races:** Go detects them at runtime with `-race`; Rust rejects them at compile time.
- **Compile times:** Go compiles much faster. Factor that into the developer loop.

## From Java, Kotlin, C#

- Objects become structs with explicit ownership; shared mutable state is explicit
  (`Arc<Mutex<T>>`) and rarer.
- Interfaces become traits; there's no class inheritance. Generics are monomorphized (no type
  erasure, no boxing of primitives).
- Exceptions become `Result`; checked-exception-like strictness without the boilerplate, thanks to `?`.
- No reflection-based frameworks: dependency injection is plain constructor arguments
  ([Architecture](../13-architecture/README.md)), serialization is compile-time (`serde` derives).

## From Python and TypeScript

- Static types everywhere, inferred locally. Types are checked at compile time and can't be
  bypassed at runtime.
- No interpreter: compile, then run a native binary. Iteration loops are slower; runtime is
  typically much faster for CPU-bound code (*recommendation*: measure your workload).
- A common path is **using Rust from Python or Node** for hot paths: PyO3/maturin and napi-rs
  ([Interoperability](../32-interoperability/README.md); described, not implemented here).

## When another language is the better choice

- Quick scripts, data exploration, notebooks: Python.
- Teams that need the shortest path to a working network service with acceptable latency, and
  value fast compiles: Go.
- Large existing JVM or .NET ecosystems and libraries you depend on: stay there, or integrate Rust
  at the edges.
- Prototypes whose design will change daily: the borrow checker's upfront design cost is highest
  when requirements are unknown.

See the full matrix in [Weaknesses and trade-offs](../00-introduction/weaknesses-and-tradeoffs.md).
