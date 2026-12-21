# Concurrency and Parallelism

## Overview

Rust's ownership rules extend to threads: the compiler rejects programs
with **data races**. It does not reject race conditions, deadlocks or
starvation; those are design problems, and this chapter covers the
patterns that avoid them. Every example is tested in
[`examples/concurrency`](../../examples/concurrency/src/lib.rs), and the
memory-ordering example is additionally **model-checked with Loom**.

## Terminology

| Term | Meaning |
|---|---|
| **Concurrency** | Structuring a program as independently progressing tasks. They *may* interleave on one core. |
| **Parallelism** | Executing at the same instant on multiple cores. |
| **Multithreading** | Multiple OS threads in one process, sharing memory. |
| **Multiprocessing** | Multiple processes with separate address spaces; communication via IPC. |
| **Asynchronous execution** | Tasks that suspend at `.await` instead of blocking a thread; see [Async](../09-async-programming/README.md). |
| **Preemptive scheduling** | The OS can interrupt a thread at any instruction (OS threads). |
| **Cooperative scheduling** | A task runs until it yields voluntarily (async tasks yield at `.await`). |
| **Data race** | Two unsynchronized accesses to the same memory, at least one a write. **Undefined behaviour**; impossible in safe Rust. |
| **Race condition** | The result depends on timing (for example check-then-act). **Possible** in safe Rust. |
| **Deadlock** | A cycle of threads, each waiting for a lock another holds. |
| **Livelock** | Threads keep reacting to each other without making progress. |
| **Starvation** | A thread never gets the resource (for example writers starved by constant readers). |
| **Backpressure** | Slowing producers down when consumers fall behind, instead of buffering without limit. |

## How Rust prevents data races: `Send` and `Sync`

- `T: Send`: a value of type `T` may be **moved** to another thread.
- `T: Sync`: `&T` may be **shared** between threads (equivalently, `&T: Send`).

Both are auto traits: a struct is `Send`/`Sync` if all its fields are.

| Type | Send | Sync | Why |
|---|---|---|---|
| `i32`, `String`, `Vec<T: Send>` | ✓ | ✓ | Plain owned data |
| `Rc<T>` | ✗ | ✗ | Non-atomic reference count |
| `Arc<T: Send + Sync>` | ✓ | ✓ | Atomic count |
| `Cell<T>`, `RefCell<T>` | ✓ (if `T: Send`) | ✗ | Unsynchronized interior mutability |
| `Mutex<T: Send>` | ✓ | ✓ | Access is serialized by the lock |
| `MutexGuard<'_, T>` | ✗ | ✓ (if `T: Sync`) | Some platforms require unlocking on the locking thread |
| raw pointers `*const T` | ✗ | ✗ | No guarantees; wrappers opt in with `unsafe impl` |

`thread::spawn` requires `F: Send + 'static`, so passing an `Rc` or a
borrowed local is a compile error, not a runtime race.

## Scoped threads (std, since 1.63)

Use `thread::scope` when the threads work on borrowed data and finish
before the function returns. You don't need `Arc` or `'static`:

*Tested:* [`scoped.rs`](../../examples/concurrency/src/scoped.rs)
```rust,ignore
{{#include ../../examples/concurrency/src/scoped.rs:chunked_sum}}
```

The borrow checker also proves that disjoint mutable chunks never overlap:

```rust,ignore
{{#include ../../examples/concurrency/src/scoped.rs:scoped_mut}}
```

## Message passing

"Do not communicate by sharing memory; share memory by communicating."
In Rust, sending a value through a channel **moves** it, so the sender
can't touch it afterwards. Ownership enforces this rule.

| Channel | Bounded | Consumers | Notes |
|---|---|---|---|
| `std::sync::mpsc::channel` | No | 1 | Unbounded: a slow consumer means unbounded memory growth |
| `std::sync::mpsc::sync_channel(n)` | **Yes** | 1 | `n = 0` is a rendezvous channel. Prefer this one. |
| `crossbeam-channel` | Both | Many | `select!`, multi-consumer |
| `tokio::sync::mpsc` | Bounded/unbounded | 1 | For async tasks |

### Pipelines with backpressure and cascading shutdown

```rust,ignore
{{#include ../../examples/concurrency/src/channels.rs:pipeline}}
```

### A worker pool

```rust,ignore
{{#include ../../examples/concurrency/src/channels.rs:worker_pool}}
```

Note the lock scope: the `MutexGuard` is a temporary in
`rx.lock()...recv()`, so it is dropped at the end of that statement and
no worker holds the lock while running a job. A `while let Ok(job) = rx.lock().unwrap().recv()`
loop would instead hold the lock for the whole loop body and serialize the pool.

## Shared state

### Mutex, lock ordering and poisoning

*Tested:* [`locks.rs`](../../examples/concurrency/src/locks.rs)
```rust,ignore
{{#include ../../examples/concurrency/src/locks.rs:lock_ordering}}
```

The test `opposite_direction_transfers_do_not_deadlock_and_conserve_money`
runs eight threads transferring in **both** directions, which is the
textbook deadlock setup, and checks that the total amount of money is
conserved.

Other deadlock-avoidance techniques: hold one lock at a time, use
`try_lock` with back-off (which risks livelock), keep critical sections
short, and never call unknown code (callbacks, trait objects) while holding
a lock.

**Poisoning.** If a thread panics while holding a `std::sync::Mutex`, the
mutex becomes poisoned, and later `lock()` calls return `Err`. Decide
deliberately:

```rust,ignore
{{#include ../../examples/concurrency/src/locks.rs:poison}}
```

### RwLock

```rust,ignore
{{#include ../../examples/concurrency/src/locks.rs:rwlock}}
```

std does not specify whether `RwLock` prefers readers or writers. The
policy depends on the OS, so writer starvation is possible on some
platforms.

### Condvar: what a bounded channel does inside

```rust,ignore
{{#include ../../examples/concurrency/src/bounded_queue.rs:queue}}
```

Three rules: always wait in a loop or with `wait_while` (spurious wakeups
are allowed), check the condition while holding the lock, and provide
timeouts.

## Atomics and memory ordering

Atomics provide lock-free operations on integers, booleans and pointers.
The `Ordering` argument controls what **other** memory becomes visible
along with the atomic operation. Rust uses the C++20 memory model.

| Ordering | Guarantees | Typical use |
|---|---|---|
| `Relaxed` | Atomicity only; no ordering with other memory | Counters, statistics, ID generators |
| `Release` (store) / `Acquire` (load) | If an Acquire load reads a value written by a Release store, everything before the store happens-before everything after the load | Publishing data, locks, flags |
| `AcqRel` | Both, for read-modify-write operations | `fetch_add` on a reference count that guards a resource |
| `SeqCst` | Acquire/Release plus a single total order of all SeqCst operations | When reasoning needs a global order (rarely needed; cheap to start with) |

*Tested and model-checked:* [`atomics.rs`](../../examples/concurrency/src/atomics.rs)
```rust,ignore
{{#include ../../examples/concurrency/src/atomics.rs:publish}}
```

### Loom: proof by exhaustive exploration

[`tests/loom.rs`](../../examples/concurrency/tests/loom.rs) runs the
protocol under [Loom](https://docs.rs/loom), which explores thread
interleavings and the values each atomic load is **allowed** to return
under the memory model:

```bash
RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release
```

Result (2026-12-13, rustc 1.100.1, loom 0.7.3, Apple M5):

| Test | Outcome |
|---|---|
| `release_acquire_publication_is_correct` | **Passes**: no explored execution reads a value other than 42 after seeing the flag |
| `relaxed_publication_is_broken` | Loom **finds an execution** where the flag is visible and the data is stale; the test is `#[should_panic(expected = "stale read")]` and passes |
| `relaxed_counter_never_loses_increments` | Passes: `Relaxed` `fetch_add` never loses updates |

On x86-64, the Relaxed bug almost never shows up in ordinary tests,
because x86 hardware does not reorder stores with other stores. ARM
(including Apple Silicon) is weakly ordered. Loom checks against the
language model, not against one CPU, which is why it catches the bug on
any machine.

Loom's limits: it needs `cfg(loom)` swaps of the std types, small
models (two or three threads, few operations; the state space explodes),
and it does not model every `SeqCst` subtlety.

### Compare-and-swap loops

```rust,ignore
{{#include ../../examples/concurrency/src/atomics.rs:cas}}
```

`compare_exchange_weak` may fail spuriously, which is fine inside a loop
and cheaper on LL/SC architectures such as ARM.

## Data parallelism with Rayon

For CPU-bound work over collections, Rayon's work-stealing pool usually
beats hand-rolled threads:

*Tested:* [`parallel.rs`](../../examples/concurrency/src/parallel.rs)
```rust,ignore
{{#include ../../examples/concurrency/src/parallel.rs:par_word_count}}
```
```rust,ignore
{{#include ../../examples/concurrency/src/parallel.rs:join}}
```

Measured speed-ups and their limits are in
[Benchmarks](../10-performance/benchmarks.md#sequential-vs-rayon).

**Work stealing.** Each worker thread has its own deque of tasks. When
idle, it steals from the back of another worker's deque. `join(a, b)`
pushes `b` for others to steal and runs `a` itself, so splitting costs a
deque operation, not a thread spawn.

## Threads, Rayon or async?

```mermaid
flowchart TD
    W["What kind of work?"] -->|"CPU-bound over a collection"| R["Rayon par_iter / join"]
    W -->|"CPU-bound, few long-lived activities"| T["std threads (scoped if borrowing)"]
    W -->|"I/O-bound, many concurrent waits (sockets, timers)"| A["async (Tokio)"]
    W -->|"I/O-bound, a handful of operations"| T2["threads are simpler"]
    A --> B["CPU-heavy step inside async?"] -->|"yes"| SB["spawn_blocking or a Rayon pool, then await the result"]
```

## Channels or shared state?

| Prefer channels when | Prefer shared state when |
|---|---|
| Data flows in one direction (pipelines, events) | Many readers need the current value (config, caches) |
| You want ownership transfer and isolation | Updates are tiny (counters → atomics) |
| You need backpressure (bounded queue) | Messaging would add copies or latency for no benefit |
| An actor owns the state and serializes access | Lock contention is measured to be low |

## Actor model

An actor is a task or thread that **owns** its state and processes
messages one at a time from a bounded inbox. Replies go back through a
oneshot channel included in the message. This removes locking from the
domain logic. The cost is mailbox latency and the need to handle a full
inbox. The async variant appears in [async patterns](../09-async-programming/patterns.md).

## Common Mistakes and Anti-Patterns

| Mistake | Consequence | Fix |
|---|---|---|
| Unbounded `mpsc::channel` between fast producer and slow consumer | Memory grows until OOM | `sync_channel(n)` |
| Holding a lock while doing I/O or calling callbacks | Contention; deadlock risk | Copy out what you need, release, then act |
| Inconsistent lock order | Deadlock | A global order (by id or address) |
| `Arc<Mutex<u64>>` counter | Needless locking | `AtomicU64` with `Relaxed` |
| `Relaxed` flag publishing data | Stale reads on weak hardware | `Release`/`Acquire` (Loom-proven above) |
| `Condvar::wait` without a loop | Spurious wakeups → logic errors | `wait_while` |
| Spawning a thread per request | Thread explosion | A pool, or async |
| Rayon inside an async task | Blocks a runtime worker | `spawn_blocking` → Rayon |
| `unwrap()` on `lock()` everywhere | One panic poisons and cascades | Decide on a poison policy |

## Testing concurrent code

- **Deterministic structure first.** Make the logic a pure function and
  test the threading shell separately.
- **Stress tests** (many iterations, many threads) find some bugs but
  prove nothing.
- **Loom** for small lock-free protocols (exhaustive, see above).
- **Miri** detects data races in `unsafe` code and some atomic misuse (planned in `docs/11-unsafe-rust`).
- **ThreadSanitizer** (`-Zsanitizer=thread`, nightly) for whole-program race detection.

## Official References

- Rust Book, ch. 16 "Fearless Concurrency": <https://doc.rust-lang.org/book/ch16-00-concurrency.html>
- `std::thread::scope`: <https://doc.rust-lang.org/std/thread/fn.scope.html>
- `std::sync` module docs: <https://doc.rust-lang.org/std/sync/index.html>
- `std::sync::atomic::Ordering`: <https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html>
- Nomicon, "Atomics": <https://doc.rust-lang.org/nomicon/atomics.html>
- Mara Bos, *Rust Atomics and Locks* (O'Reilly, 2023), free online: <https://marabos.nl/atomics/>
- Loom: <https://docs.rs/loom> · Rayon: <https://docs.rs/rayon>
