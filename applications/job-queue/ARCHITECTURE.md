# Architecture

```text
 clients ──HTTP──▶ jobs api ──INSERT──▶ PostgreSQL ◀──claim / heartbeat / result── jobs worker × N
                                        jobs table           NOTIFY 'jobs' ─────────▶ (wake-up hint)
```

| Module | Responsibility |
|---|---|
| `store.rs` | All SQL: submit (idempotent), claim, heartbeat, fenced result writes, release, reaper, purge |
| `worker.rs` | Claim loop, bounded concurrency, handler isolation, timeouts, heartbeats, reaper loop, shutdown |
| `retry.rs` | Backoff policy |
| `api.rs` | HTTP API, bearer-token check, queue metrics |
| `metrics.rs` | Worker counters and duration histogram (Prometheus text) |
| `handlers.rs` | Demo handlers |

## Job lifecycle

```text
            submit                claim (attempts+1, new lease_id)
  ────────▶ queued ───────────────────────────────▶ running ──success──▶ succeeded
             ▲  ▲  │cancel                          │ │ │ │
             │  │  ▼                                │ │ │ └─permanent error / attempts used up──▶ dead
             │  │ cancelled ◀── cancel requested ───┘ │ │                                          │
             │  └──── retryable error (run_at = now + backoff) ┘ │                                │
             └─────── lease expired (reaper) / graceful release ─┘                                │
             └─────────────────────────── manual retry (attempts = 0) ◀── dead | cancelled ───────┘
```

All state lives in one row. Every transition is one SQL statement, so there is no half-applied state.

## Claim, lease, heartbeat, fencing

1. **Claim.** `WITH next AS (SELECT … WHERE queue = $1 AND status = 'queued' AND run_at <= now()
   ORDER BY priority DESC, run_at, id LIMIT $n FOR UPDATE SKIP LOCKED) UPDATE … SET status = 'running',
   attempts = attempts + 1, locked_by = worker, lease_id = gen_random_uuid(), lease_until = now() + lease`.
   Concurrent workers skip rows that others are locking, so claims never block one another and never
   overlap. A worker claims only as many jobs as it has free slots (semaphore permits).
2. **Heartbeat.** Every `lease / 3`, one statement renews the leases of the jobs the worker is
   *actually running* (`WHERE lease_id = ANY($tokens)`) and returns which are still held and which
   have a cancel request. Missing token → `LeaseLost`: the handler is cancelled and its result discarded.
3. **Fencing.** Every result write (`complete`, `retry_later`, `bury`, `mark_cancelled`, `release`)
   carries `WHERE id = $1 AND lease_id = $2 AND status = 'running'`. A late writer, whose lease was
   reaped and possibly given to another attempt (even on the same worker), changes nothing
   (`fenced_writes` metric).
4. **Reaper.** Every worker runs it every `REAP_INTERVAL_SECS`. It requeues `running` rows whose
   lease expired, or dead-letters them if attempts are used up. Concurrent reapers are safe (`SKIP LOCKED`).
5. **Self-fencing.** If a worker can't renew for a whole lease (database unreachable), it cancels its
   own handlers, because by then the reaper may have handed their jobs to someone else.

Wake-ups: an `AFTER INSERT OR UPDATE OF status` trigger runs `pg_notify('jobs', queue)` when a job
becomes ready now. Workers `LISTEN`, but notifications are only hints. Workers also poll
(`POLL_INTERVAL_MS`), so a lost notification costs latency, never a lost job. A claim that fills
every free slot loops immediately, without waiting.

## Delivery semantics

**At least once.** A job that reaches `succeeded` ran to completion at least once. It may have run
(partly or fully) more than once when:

| Scenario | What happens | Duplicate? |
|---|---|---|
| Worker crashes (SIGKILL, OOM, host loss) mid-job | Lease expires → reaper requeues → another worker runs it | Yes: side effects of the partial first run may have happened |
| Worker finishes but crashes before the result write commits | Same as above | **Yes: full duplicate** |
| Result write fails 4 times (DB unreachable) | Row stays `running` until the lease expires → requeued | Yes |
| Network partition: worker can't heartbeat for a whole lease | Self-fencing cancels the handler; the reaper requeues | Possible: cancellation is cooperative |
| GC/stop-the-world pause longer than the lease | Lease reaped and reassigned; the paused attempt's result write is fenced | Yes, but only one result is recorded |
| Graceful shutdown (SIGTERM) | In-flight jobs finish within the grace period; the rest are cancelled and released without using an attempt | Released jobs restart from scratch |
| Normal operation, no faults | Each claim is exclusive | No (tested: 120 jobs, 3 workers, every job ran exactly once) |

**Exactly-once effects** are the handler's job:
- Use `ctx.id` (stable across attempts) as an idempotency key toward downstream APIs.
- Make writes upserts keyed by the job id.
- For effects in the same PostgreSQL database, write them in the *same transaction* as the
  completion. That is the only true exactly-once and needs a store API extension; see LIMITATIONS.

**At most once** isn't offered; set `max_attempts = 1` to approximate it. A crash then dead-letters
the job (after the lease expires) instead of retrying it.

## Crash recovery

| Failure | Detection | Recovery time |
|---|---|---|
| Worker process dies | Its leases stop being renewed | ≤ lease + reap interval (10 s + 5 s in compose); measured below |
| API process dies | Load balancer / orchestrator | Stateless: restart; submissions retried with the same Idempotency-Key are not duplicated |
| PostgreSQL restarts | Errors in claim/heartbeat/write (`db_errors`) | Workers keep retrying; LISTEN reconnects on the next `recv`; polling covers the gap |
| Stuck handler | `JOB_TIMEOUT_SECS` | Handler task aborted, attempt counted as a retryable failure |
| Panicking handler | `JoinError` from the handler's own task | Counted as a retryable failure; the worker keeps running |

Measured with `docker compose` (2 workers × 8 slots, lease 10 s, 200 jobs × 1.5 s): SIGKILL on one
worker while it held 8 jobs → the other worker's reaper requeued all 8, and all 200 jobs succeeded
30 s after the kill. 192 jobs ran once and the 8 interrupted ones twice (`attempts = 2`).

## Concurrency and resources

- Per worker: at most `CONCURRENCY` handlers (semaphore), each in its own task (panic isolation,
  abortable on timeout). Plus one heartbeat task, one reaper task, one LISTEN connection.
- Database connections per worker: 1 (LISTEN) + bursts for claim/heartbeat/writes. `DB_MAX_CONNECTIONS`
  bounds them; (workers + API) × pool must stay below PostgreSQL `max_connections`.
- Memory: the claimed jobs' payloads (≤ 256 KiB each via the API) plus handler state.
- Table growth: finished jobs are purged after `RETENTION_DAYS` (succeeded and cancelled only; dead
  letters stay until retried or deleted). Partial indexes keep claim and reap scans proportional to
  queued and running rows, not to history.
