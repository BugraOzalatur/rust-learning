# Performance

## Measurements

`cargo run --release --example load`: PostgreSQL 17-alpine in Docker (Docker Desktop on the same
machine) and the app in-process. Apple M5 (10 cores), macOS 26, rustc 1.100.1, pool of 10
connections, 1 000 seeded tasks, keep-alive clients, warm-up excluded. Two runs:

| Scenario | Clients | Run 1 | Run 2 |
|---|---|---|---|
| `GET /v1/tasks?limit=20` (auth lookup + list) | 32 | 4 613 req/s · p50 6.78 ms · p99 9.77 ms | 4 451 req/s · p50 6.81 ms · p99 12.97 ms |
| `POST /v1/tasks` (auth lookup + insert) | 32 | 5 707 req/s · p50 5.44 ms · p99 10.23 ms | 5 540 req/s · p50 5.60 ms · p99 10.17 ms |
| `POST /v1/auth/login` (Argon2id) | 8 | 233 req/s · p50 33.4 ms · p99 44.3 ms | 265 req/s · p50 28.7 ms · p99 39.5 ms |
| `GET /health/live` (no DB) | 32 | 119 695 req/s · p50 258 µs | 123 285 req/s · p50 251 µs |

## Reading the numbers

- **The database round trips dominate.** Each authenticated request makes two queries (session
  lookup, then the work), and 32 clients share 10 connections, so requests queue for the pool. Pure
  HTTP overhead is ~0.25 ms (`/health/live`). Listing is slower than inserting because it reads and
  serializes 20 rows.
- **Logins are bounded by Argon2 by design.** With 4 permits (`PASSWORD_HASH_CONCURRENCY`),
  throughput ≈ 4 ÷ hash time, so 233–265 logins/s implies **~15–17 ms per hash** on this machine
  (derived, not timed separately). The ~30 ms median includes waiting for a permit: 8 clients share
  4 permits. Raising the concurrency trades memory (19 MiB each) and CPU for login throughput.
- Docker Desktop runs PostgreSQL in a VM on macOS: on Linux with a native database, expect lower latency.

Single machine, two runs: an indication of where time goes, not a capacity promise. Measure in
the target environment with a production-shaped dataset.

## Tuning knobs

| Knob | Effect |
|---|---|
| `DB_MAX_CONNECTIONS` | Throughput ceiling for DB-bound endpoints; keep (replicas × pool) under PostgreSQL's `max_connections` |
| `DB_ACQUIRE_TIMEOUT_SECS` | How long requests queue for a connection before 503 |
| `PASSWORD_HASH_CONCURRENCY` | Login throughput vs memory (19 MiB per concurrent hash) |
| `REQUEST_TIMEOUT_SECS` | Upper bound on any request |

## Next optimizations (not done; measure first)

Cache session lookups for a few seconds (trades revocation latency); return fewer columns in list
views; add a partial index if `status` filtering dominates; batch inserts for bulk imports.
