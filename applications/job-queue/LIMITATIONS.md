# Limitations

**Status:** a demonstration of production practices, verified by tests, Docker fault injection and
a throughput measurement on one machine. It has not run under real traffic.

- **At-least-once only.** No transactional "complete together with my side effects" API: the
  store's writes use their own statements. Adding `Store::complete_in(tx, …)` would let handlers
  commit PostgreSQL effects atomically with completion.
- **Throughput** is bounded by one PostgreSQL primary (thousands of jobs per second measured here).
- **Cancellation is cooperative**; a non-cooperative handler runs until its timeout.
- **No per-queue rate limits, concurrency caps across workers, or fairness between tenants.**
  Priority is strict within a queue, so low-priority jobs can starve under constant high-priority load.
- **No cron or recurring jobs.** Submit with `run_at`; see `applications/scheduler` for cron logic.
- **No workflows**: no job dependencies, chains or batches.
- **Single bearer token** for the API; no per-client identities or scopes.
- **Idempotency keys** live as long as the job row (purged with succeeded jobs after the retention period).
- **Clock:** leases and `run_at` use the database clock. Worker clocks don't matter, except for the
  self-fencing timer, which measures elapsed time locally.
- Measurements come from Apple M5 with Docker Desktop; Linux numbers will differ.
