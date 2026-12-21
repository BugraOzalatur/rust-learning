# Async Patterns for Production (Tokio)

## Overview

Every pattern here is implemented and tested in
[`examples/async-patterns`](../../examples/async-patterns/src/lib.rs)
(25 tests). Time-based tests use Tokio's **paused clock**
(`#[tokio::test(start_paused = true)]`). The runtime skips ahead whenever
all tasks are idle, so a test of a 2-second rate limit runs in
milliseconds and gives the same result every time.

Dependencies (resolved 2026-12-13): `tokio 1.54.2` with only the features
used (`rt`, `rt-multi-thread`, `macros`, `sync`, `time`, `net`,
`io-util`; plus `test-util` in dev), and `tokio-util 0.7.20`
(`CancellationToken`).

## Bounded concurrency

```rust,ignore
{{#include ../../examples/async-patterns/src/bounded.rs:bounded}}
```

The test `respects_limit_and_preserves_order` records peak in-flight jobs
(exactly 3 for `limit = 3`) and checks that results come back in input
order even though jobs finish out of order. Alternatives:
`tokio::sync::Semaphore` with `acquire_owned` (when tasks are spawned from
many places) or `futures::StreamExt::buffer_unordered` (stream style).

## Retry with exponential backoff and jitter

```rust,ignore
{{#include ../../examples/async-patterns/src/retry.rs:policy}}
```
```rust,ignore
{{#include ../../examples/async-patterns/src/retry.rs:retry}}
```

Checklist before retrying anything:

- [ ] Is the error **transient**? (timeout, 503, connection reset: yes; 400 or validation: no)
- [ ] Is the operation **idempotent**, or does it carry an idempotency key?
- [ ] Is there a **budget** (attempts and/or total deadline)?
- [ ] Is there **jitter**?
- [ ] Do retries at different layers multiply? (3 layers × 3 retries = 27 calls.)

## Rate limiting

```rust,ignore
{{#include ../../examples/async-patterns/src/rate_limit.rs:bucket}}
```

`burst_then_sustained_rate` checks that 25 acquisitions with burst 5 and
10/s take 2.0 s (±10 ms) of virtual time. For HTTP services, prefer
rejecting with `429` (`try_acquire`) over queueing callers without limit,
and key buckets per client. `tower::limit` and `governor` are the
ecosystem options.

## Timeouts

- Put a timeout around the **whole** operation, not just individual steps:
  `tokio::time::timeout(d, op)` (see `http::get`).
- Propagate deadlines. Pass an `Instant` down and use `timeout_at`, so
  nested calls share one budget instead of each starting a fresh one.
- A timeout **drops** the inner future, so it must be
  [cancellation-safe](#cancellation-safety).
- For writes, a timeout means **unknown outcome**: the server may have
  committed. Retry only with idempotency keys.

## Cancellation safety

Cancellation in async Rust **is dropping a future**. `select!`, `timeout`,
`JoinHandle::abort` and dropping a `JoinSet` all do it, at whatever
`.await` the future is suspended on.

```rust,ignore
{{#include ../../examples/async-patterns/src/cancellation.rs:not_cancel_safe}}
```

The test `naive_version_loses_a_message_on_timeout` shows message `1`
disappearing after a `select!` timeout fires between the two `recv`s.

```rust,ignore
{{#include ../../examples/async-patterns/src/cancellation.rs:cancel_safe}}
```

Rules:

1. Check the docs. Tokio documents cancel safety per method: `mpsc::Receiver::recv`
   is cancel-safe, while `AsyncReadExt::read_exact` and
   `tokio::io::copy` are not.
2. Keep partial progress in state that **outlives** the future (a struct
   field), not in locals of the future.
3. In `select!` loops, create long-lived futures **once**, outside the
   loop (`let fut = pin!(op());` and select on `&mut fut`), so they are not
   recreated and dropped on every iteration.
4. Never rely on `Drop` running async cleanup. `Drop` is synchronous; use
   explicit `shutdown().await` methods.

## Graceful shutdown

```rust,ignore
{{#include ../../examples/async-patterns/src/shutdown.rs:service}}
```

Tested scenarios:

| Test | Scenario | Result |
|---|---|---|
| `closing_the_queue_drains_everything` | Producer finishes and drops the sender | All 10 jobs complete |
| `in_flight_jobs_finish_within_grace_period` | Cancel at t = 1.5 s with 1 s jobs on 2 workers | 4 completed (2 done + 2 in flight); nothing new started |
| `stuck_jobs_are_aborted_after_grace` | A job that never finishes | Aborted after the 100 ms grace period; reported |

In a real binary, connect the token to OS signals:

```rust,ignore
tokio::select! {
    _ = tokio::signal::ctrl_c() => token.cancel(),          // needs tokio feature "signal"
    report = run_workers(rx, 8, token.clone(), grace, handle) => { /* queue closed */ }
}
```

Kubernetes sends SIGTERM, then SIGKILL after `terminationGracePeriodSeconds`
(30 s by default). Keep your grace period shorter than that.

## Actors

```rust,ignore
{{#include ../../examples/async-patterns/src/actor.rs:actor}}
```

Properties: no locks, bounded mailbox (backpressure), and a clean exit
when the last handle drops. Costs: one message round trip per request, and
the actor is a serialization point. Don't put slow work inside it; spawn
that work and send the result back.

## Blocking work inside async

Never block a runtime worker thread. That includes `std::thread::sleep`,
blocking file or DB drivers, and CPU loops longer than about 10–100 µs
between `.await`s. That rule of thumb comes from Tokio maintainer Alice Ryhl's post
"Async: What is blocking?" (<https://ryhl.io/blog/async-what-is-blocking/>).

| Work | Use |
|---|---|
| Blocking I/O (sync DB client, `std::fs`) | `tokio::task::spawn_blocking` (a separate, larger thread pool) |
| Heavy CPU (hashing, compression, parsing) | `spawn_blocking`, or a Rayon pool fed through a oneshot channel |
| Long CPU loop that must stay on the task | Periodic `tokio::task::yield_now().await` |
| Holding a `std::sync::Mutex` | Fine, **if** it is never held across `.await` (see `rate_limit.rs`) |
| A lock held across `.await` | `tokio::sync::Mutex` (see `shutdown.rs`) |

## Concurrent HTTP requests

[`http.rs`](../../examples/async-patterns/src/http.rs) contains a
deliberately minimal HTTP/1.1 client. It exists so the concurrency,
timeout and limit patterns can be tested against a real in-process server
without network access or a large dependency tree. **Use `reqwest` in real
code.**

```rust,ignore
{{#include ../../examples/async-patterns/src/http.rs:get}}
```
```rust,ignore
{{#include ../../examples/async-patterns/src/http.rs:fetch_all}}
```

[Integration tests](../../examples/async-patterns/tests/http.rs) (real
sockets on 127.0.0.1) check that:

- 12 requests with `concurrency = 4` never exceed 4 simultaneous server
  connections, but do overlap; peak is measured by the server.
- A 2 s response with a 100 ms timeout fails with `Timeout`, which is retryable.
- A 2 MiB response is rejected (`TooLarge`) after reading at most 1 MiB + 1 byte.
- `"/x\r\nHost: evil"` is rejected before any connection is made (header injection).
- One request timing out doesn't affect the others.

## Common Mistakes

| Mistake | Consequence | Fix |
|---|---|---|
| `tokio::spawn` in an unbounded loop | Memory and socket exhaustion | `run_bounded` / `Semaphore` / `JoinSet` with a limit |
| Unbounded channels | Hidden unbounded queue | `mpsc::channel(n)` |
| `std::thread::sleep` in a task | Stalls every task on that worker | `tokio::time::sleep` |
| No timeout on network calls | Hung tasks pile up | `timeout` around the whole call |
| Infinite or unjittered retries | Retry storms | Budget + full jitter |
| `std::sync::MutexGuard` across `.await` | Future becomes `!Send`; deadlock risk | Drop the guard first, or use `tokio::sync::Mutex` |
| Non-cancel-safe future in `select!` loop | Silent data loss | Keep state in a struct; check method docs |
| Detached tasks with no shutdown path | Work killed mid-way on exit | `CancellationToken` + `JoinSet` + grace period |
| `block_on` inside async code | Panics or deadlocks | `.await`, or `spawn_blocking` → `Handle::block_on` |

## Official References

- Tokio tutorial: <https://tokio.rs/tokio/tutorial>
- Tokio, "Graceful Shutdown": <https://tokio.rs/tokio/topics/shutdown>
- `tokio::select!` (cancellation safety section): <https://docs.rs/tokio/latest/tokio/macro.select.html>
- `tokio::task::spawn_blocking`: <https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html>
- `tokio_util::sync::CancellationToken`: <https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html>
- AWS Architecture Blog, "Exponential Backoff And Jitter" (2015): <https://aws.amazon.com/blogs/architecture/exponential-backoff-and-jitter/>
- Kubernetes, pod termination: <https://kubernetes.io/docs/concepts/workloads/pods/pod-lifecycle/#pod-termination>
