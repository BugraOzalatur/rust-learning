# Async Rust: How It Works

## Overview

`async`/`.await` lets one thread make progress on many tasks that spend
most of their time waiting (sockets, timers, channels). This chapter
builds async from the bottom up, using
[`examples/async-internals`](../../examples/async-internals/src/lib.rs):
std only, no `unsafe`, 8 tests. Production patterns on Tokio are in
[Async patterns](patterns.md).

> **Async is not automatically faster.** It helps when you have *many*
> concurrent waits and want to avoid one OS thread (and its stack) per
> wait. For CPU-bound work it adds overhead. For a handful of blocking
> operations, threads are simpler. See the
> [decision diagram](../08-concurrency/README.md#threads-rayon-or-async).

## The pieces

```mermaid
flowchart LR
    subgraph Runtime
      EX["Executor<br/>(run queue of tasks)"]
      RE["Reactor<br/>(epoll/kqueue/IOCP, timers)"]
    end
    T["Task = top-level Future<br/>(a state machine)"] -->|"poll(cx)"| F["leaf future<br/>(socket read, timer)"]
    F -->|"Pending + register cx.waker()"| RE
    RE -->|"event ready → waker.wake()"| EX
    EX -->|"re-poll the task"| T
```

| Piece | Role | In this repository |
|---|---|---|
| `Future` | `fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<Output>` | [`futures.rs`](../../examples/async-internals/src/futures.rs) |
| `Poll` | `Ready(value)` or `Pending` | |
| `Waker` | Handle that says "poll this task again"; obtained from `cx.waker()` | built from `std::task::Wake` |
| Executor | Polls tasks whose wakers fired | [`block_on.rs`](../../examples/async-internals/src/block_on.rs), [`executor.rs`](../../examples/async-internals/src/executor.rs) |
| Reactor | Turns OS events into `wake()` calls | simulated by a thread per `Timer` |
| Runtime | Executor + reactor + timers + I/O types (Tokio, smol, Embassy) | [Async patterns](patterns.md) |

## The `poll` contract

```rust,ignore
{{#include ../../examples/async-internals/src/futures.rs:timer}}
```

Three rules that every hand-written future must follow:

1. Return `Pending` **only after** arranging for the current waker to be
   called. Otherwise the task hangs forever. Nothing re-polls a future
   automatically.
2. Store the **latest** waker. A task can migrate between threads, so its
   waker can change between polls.
3. Don't poll a future again after it returned `Ready`. That is a contract
   violation; implementations may panic.

## What `async fn` compiles to

An `async fn` returns an anonymous type implementing `Future`. It is a state
machine with one state per `.await` point, storing the locals that are
alive across that point. The compiler implements this as a coroutine; the
exact layout is an implementation detail.

```rust,ignore
{{#include ../../examples/async-internals/src/state_machine.rs:async_fn}}
```

The same thing written by hand:

```rust,ignore
{{#include ../../examples/async-internals/src/state_machine.rs:manual}}
```

The test `hand_written_and_compiler_generated_agree` shows that both
produce 111.

### Consequences you can observe

**Futures are lazy.** Calling an `async fn` runs no code. A future that is
never awaited or spawned does nothing; the `unused_must_use` lint warns
about this.

**Future size = live state.** Measured with
`cargo run -p async-internals --example sizes` (rustc 1.100.1,
aarch64-apple-darwin, identical in debug and release):

| Future | Size |
|---|---:|
| async block holding `[u8; 1024]` **across** an `.await` | 1026 bytes |
| async block whose `[u8; 1024]` dies **before** the `.await` | 8 bytes |
| compiler-generated `sum_after_delays(..)` | 80 bytes |
| hand-written `SumAfterDelays` | 40 bytes |

The first two rows show why you should drop large buffers before an
`.await`, or box them. Deeply nested futures with big locals can overflow
the stack when they are created on it; `Box::pin` large futures. The last
two rows show that this rustc does not lay out the generated state machine
as tightly as a hand-written enum. It is an observation, not a rule, and it
may change between compiler versions. It does not mean hand-writing
futures is generally worthwhile.

## Pinning, briefly

Generated futures may hold references to their **own** locals across an
`.await` (`let r = &buf; something.await; use(r)`). Moving such a future in
memory would leave `r` dangling, so it must not move after it is first
polled. `Pin<&mut Self>` encodes that promise. Types that contain no
self-references implement `Unpin` (most types do), and for those `Pin` has
no effect.

- `std::pin::pin!(fut)` pins on the stack (used in our `block_on`).
- `Box::pin(fut)` pins on the heap (used in our executor and `join`).
- Our `Join` implements `Unpin` manually; the comment there explains why
  that is sound.

## Executors

### The smallest correct executor

```rust,ignore
{{#include ../../examples/async-internals/src/block_on.rs:block_on}}
```

### A run queue with many tasks

```rust,ignore
{{#include ../../examples/async-internals/src/executor.rs:executor}}
```

The test `tasks_interleave_at_await_points_in_fifo_order` shows
**cooperative scheduling**: two tasks alternate exactly at their
`yield_now().await` points (`a0 b0 a1 b1 a2 b2`). A task that never reaches
an `.await` would keep the thread to itself. The test
`many_timers_wait_concurrently_on_one_thread` runs 20 tasks that each wait
100 ms; together they finish in roughly 100 ms on **one** thread.

### What real runtimes add

| Concern | Teaching executor | Tokio (multi-thread runtime) |
|---|---|---|
| Event source | Thread per timer | One reactor on epoll/kqueue/IOCP; hierarchical timer wheel |
| Threads | 1 | Worker per core + **work stealing** + a separate blocking pool |
| Queue | `mpsc` channel | Per-worker local queues + a global injection queue + a LIFO slot |
| Fairness | FIFO | Cooperative **budget**: a task is forced to yield after a number of operations |
| Wakers | `Arc<Task>` via `Wake` | Custom `RawWaker` vtable, intrusive reference counts |
| Spawning | Fire and forget | `JoinHandle` (await, abort), `JoinSet`, task IDs, panic capture |
| Cancellation | None | Drop or `abort()`; see [cancellation safety](patterns.md#cancellation-safety) |

## Combinators: concurrency without threads

```rust,ignore
{{#include ../../examples/async-internals/src/futures.rs:join}}
```

`join` polls both children inside **one** task, so its two 150 ms timers
complete in about 150 ms, not 300 ms (test `join_waits_concurrently_not_sequentially`).
`select` is the same idea, except it returns when the *first* child
completes and **drops** the other. Dropping is how cancellation works,
which leads to [cancellation safety](patterns.md#cancellation-safety).

## Async in traits

- `async fn` in traits has been stable since Rust 1.75 for static dispatch.
- Such traits are **not dyn-compatible**. For `dyn Trait`, return
  `Pin<Box<dyn Future<Output = T> + Send + '_>>` by hand, or use the
  `async-trait` crate (which boxes for you).
- `Send` bounds on the returned future can't be written directly in the
  trait. Return-type notation is still being designed. A common
  workaround is to declare `fn foo(&self) -> impl Future<Output = T> + Send`.

## Exercises

1. Add `select(a, b)` to `futures.rs`, returning `Either<A::Output, B::Output>`. Write a test showing the loser is dropped (use a `Drop` impl that sets a flag).
2. Make the executor multi-threaded: N worker threads sharing the receiver. What needs to change for `Task`? (Hint: nothing about `Wake`; think about the run loop and `live`.)
3. Replace the thread-per-timer with one timer thread that holds a `BinaryHeap` of deadlines.

## Official References

- Async book: <https://rust-lang.github.io/async-book/>
- `std::future::Future`: <https://doc.rust-lang.org/std/future/trait.Future.html>
- `std::task::Wake`: <https://doc.rust-lang.org/std/task/trait.Wake.html>
- `std::pin` module docs: <https://doc.rust-lang.org/std/pin/index.html>
- RFC 2394 (async/await): <https://rust-lang.github.io/rfcs/2394-async_await.html>
- RFC 2349 (Pin): <https://rust-lang.github.io/rfcs/2349-pin.html>
- Tokio docs: <https://docs.rs/tokio>
