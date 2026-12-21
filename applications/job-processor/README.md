# job-processor (intermediate)

In-process background jobs on Tokio.

```bash
cargo run -q -p job-processor -- 20    # simulated jobs: flaky ones retry, invalid ones dead-letter
```

| Feature | Implementation |
|---|---|
| Backpressure | Bounded `mpsc` queue; `submit` uses `try_send` and returns `QueueFull` (caller sheds or retries) |
| Bounded concurrency | `Semaphore`, acquired **per attempt** and released during backoff |
| Retries | `Failure::Retryable` vs `Permanent`; per-attempt timeout counts as retryable |
| Backoff | `min(base·2ⁿ, max)` with full jitter (deterministic xorshift, no RNG dependency) |
| Dead letters | List with the last error; `requeue_dead` re-submits |
| Idempotency | Optional key: re-submitting returns the existing job id |
| Cancellation | Per-job `CancellationToken` (children of the shutdown token); queued jobs are skipped, running ones dropped at the next `.await` |
| Status & metrics | `Status` per job; relaxed atomic counters |
| Graceful shutdown | `closing` signal → `rx.close()` → drain buffered + running jobs within a grace period → hard cancel |

**Delivery semantics.** At-least-once *attempts* within one process: a handler that timed out may
have done its side effect before being dropped and then runs again, so handlers must be
idempotent. Nothing is persisted, so a crash loses queued and running jobs. The distributed
job system (T-075) adds persistence and crash recovery.

**Testing.** All timing tests use `#[tokio::test(start_paused = true)]`, so backoff and timeouts take
no real time. The concurrency test counts active handlers with a drop guard: a counter decremented
after an `.await` silently breaks when a timeout drops the future. The first version of the test
did exactly that and reported a false "limit exceeded".

Not covered: priorities, scheduled/delayed jobs, rate limiting per job kind.
