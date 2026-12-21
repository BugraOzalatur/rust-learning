# Design decisions

## 1. PostgreSQL as the queue
Many teams already run PostgreSQL. `FOR UPDATE SKIP LOCKED` (PostgreSQL 9.5+) gives non-blocking,
non-overlapping claims, and transactions make every state change atomic. Jobs are queryable with
SQL: dead letters, history, statistics. The cost is throughput (thousands of jobs per second here,
see PERFORMANCE.md, versus far more for Kafka or Redis streams) and write load on the primary.
A dedicated broker pays off past that scale or for fan-out/streaming, which this isn't.

## 2. Leases with fencing tokens, not row locks held during execution
Holding a transaction open for the whole job ties up a connection per running job and gives up
work on any connection blip. Instead a claim is a short transaction, and ownership is a lease
(`lease_until`) renewed by heartbeat.

**Fencing by worker id is not enough.** That was this project's first version, and testing it
surfaced two holes:
- a stale attempt could overwrite a later claim of the same job by the same worker;
- a claim whose response was lost was renewed forever by that worker's heartbeat.

Each claim therefore gets a fresh `lease_id`. Heartbeats renew only tokens the worker is running,
and every write must present its token. (Regression test: `lease_tokens_fence_claims_of_the_same_worker`.)

## 3. At least once, stated plainly
Exactly-once delivery across a crash is impossible without the side effect joining the queue's
transaction. The system makes duplicates rare (leases, fencing, graceful release), visible
(`attempts`, `last_error`, `lease_lost`, `reaped`) and bounded (`max_attempts`). It documents the
cases where they happen (ARCHITECTURE.md) and hands handlers a stable `ctx.id` for idempotency.

## 4. Attempts count claims; graceful release gives the claim back
Counting at claim time means a job that crashes its worker every time (OOM on a poison payload)
still exhausts `max_attempts` and gets dead-lettered, instead of looping forever. A graceful
shutdown isn't the job's fault, so `release` decrements the count again.

## 5. Capped exponential backoff with full jitter
`delay = random(0 ..= min(max, base · 2^(n−1)))`. Jobs that fail together (a dependency outage)
come back spread out instead of in synchronized waves. Randomness comes from `RandomState`
(randomly keyed per process), so no RNG dependency is needed. The delay is stored as `run_at`, so
it survives restarts, and a waiting retry holds no worker slot.

## 6. Retryable vs permanent errors
Handlers choose: `JobError::Retryable` (timeouts, 5xx, contention) or `JobError::Permanent`
(invalid payload, 4xx). Panics and timeouts count as retryable: they are often transient, and
`max_attempts` bounds the cost when they aren't. An unknown `kind` is dead-lettered immediately.

## 7. Cooperative cancellation plus a hard timeout
Killing a task at an arbitrary `.await` can leave external effects half done, so cancellation is a
`CancellationToken` the handler observes. The job timeout aborts the handler task as the hard
bound. A cancel request reaches a running job at the next heartbeat (≤ lease / 3). A handler that
finishes successfully anyway is recorded as `succeeded`: the work happened.

## 8. LISTEN/NOTIFY as a hint, polling as the guarantee
Notifications cut pickup latency when idle but are lost while the listener reconnects, and
the documentation of `PgListener::recv` (sqlx 0.8.6) does not state whether it is cancel-safe inside `select!`. Correctness
therefore never depends on them.

## 9. Idempotency keys scoped per queue, request-checked
A repeated key with the same kind and payload returns the original job (200). A repeated key with
a different request is 409, so a client bug doesn't silently get someone else's job. `ON CONFLICT
DO NOTHING` plus a re-read is race-free: 16 concurrent duplicates produce exactly one insert (tested).

## 10. Dead letters are rows, not a separate queue
Status `dead` with `last_error` and the full payload. Inspect with `GET /v1/jobs?status=dead`,
requeue with `POST /v1/jobs/{id}/retry` (fresh attempt budget), discard with `DELETE`. They are
excluded from automatic purging.

## 11. Closures, not a handler trait
`Registry::register("kind", |ctx| async { … })` stores boxed closures. There is no trait to
implement, and a trait wouldn't add anything a closure doesn't already give.
