# Performance

## Queue overhead

`cargo run --release --example throughput`: 5 000 pre-inserted jobs with a no-op handler, time
until all are `succeeded`. Each job costs one share of a batched claim plus one result write.
Apple M5 (10 cores), macOS 26, rustc 1.100.1, PostgreSQL 17-alpine in Docker Desktop (VM) on the same
machine, one connection pool of 40 shared by all workers, defaults otherwise. Two runs:

| Workers × slots | Run 1 | Run 2 |
|---|---|---|
| 1 × 1 | 1 501 jobs/s | 1 645 jobs/s |
| 1 × 8 | 5 352 jobs/s | 5 912 jobs/s |
| 1 × 32 | 7 401 jobs/s | 7 632 jobs/s |
| 4 × 8 | 7 738 jobs/s | 6 758 jobs/s |
| 8 × 8 | 9 072 jobs/s | 7 648 jobs/s |

## Reading the numbers

- **One slot is bounded by round trips.** Each job needs a claim and a result write, about
  0.6–0.7 ms together here.
- **Slots overlap round trips.** Throughput rises up to ~8 slots.
- **The database is the shared bottleneck.** Beyond ~32 slots in total, more workers add
  contention on the same rows and indexes, not throughput: 4 × 8 and 8 × 8 are within run-to-run
  noise of 1 × 32. The spread between the two runs (up to 16 %) is that noise; treat differences
  below it as none.
- Real handlers dominate these costs. With a 100 ms handler, 8 slots process ≈ 80 jobs/s per
  worker regardless of queue overhead, and capacity scales with total slots until the database
  saturates.
- Docker Desktop's VM adds latency to every query. Expect different, probably better, absolute
  numbers on Linux with a native database.

These are single-machine measurements, two runs each. Measure in the target environment.

## Latency

Pickup latency for an idle worker is notification-driven: `pg_notify` at insert commit wakes
listening workers. Without a notification (listener reconnecting) it is at most `POLL_INTERVAL_MS`.
Not measured separately; the integration tests bound it loosely (jobs start within the test timeouts).

## Capacity knobs

| Knob | Effect |
|---|---|
| `CONCURRENCY` | Slots per worker. I/O-bound handlers: tens; CPU-bound: about the core count (use `spawn_blocking`) |
| Worker replicas | Scale out; watch PostgreSQL CPU and connections |
| `LEASE_SECS` | Shorter = faster crash recovery, more heartbeat writes (1 statement per worker every lease/3) |
| `POLL_INTERVAL_MS` | Idle polling load vs worst-case pickup latency |
| `RETENTION_DAYS` | Table size; purge runs in batches of 1 000 per reap |
| `DB_MAX_CONNECTIONS` | Per process; sum over processes < PostgreSQL `max_connections` |

The table's write load is about 3 row updates per successful job (claim, any heartbeats, result).
Autovacuum must keep up: monitor dead tuples on `jobs` at sustained high rates.
