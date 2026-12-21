# Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| Jobs stay `queued` | No worker serves that queue, workers at full capacity, or `run_at` in the future | Check `QUEUES`, `jobs_worker_in_flight`, the job's `run_at` |
| `oldest_ready_seconds` keeps growing | Backlog: arrival rate > capacity | More replicas or `CONCURRENCY`, faster handlers; check DB CPU |
| `attempts > 1` on succeeded jobs | Retries (see `last_error`) or crash recovery | Expected with at-least-once; make the handler idempotent |
| `jobs_worker_reaped_total` rising | Workers dying (OOM, kills) or stalling past the lease | Worker logs and exit codes; raise memory; raise `LEASE_SECS` if handlers block the runtime |
| `fenced_writes` / `lease lost` warnings | Heartbeats late: DB slow, worker runtime blocked (CPU work on async threads), lease too short | Move CPU work to `spawn_blocking`; raise `LEASE_SECS`; check DB latency |
| Jobs `dead` with "no handler registered" | The worker build doesn't know that `kind` | Deploy the handler, then retry the dead letters |
| Jobs `dead` with "attempts exhausted" | A dependency is down for longer than the backoff covers | Fix the dependency, then retry (`POST …/retry`), or raise `max_attempts` / `RETRY_MAX_SECS` |
| Cancel returns 202 but the job keeps running | The handler ignores `ctx.cancel` | Make it cooperative; `JOB_TIMEOUT_SECS` is the hard bound |
| Worker log: `LISTEN unavailable; polling only` | Connection to PostgreSQL failed at start | Works anyway, with up to `POLL_INTERVAL_MS` pickup latency; fix connectivity |
| 409 on submit | Idempotency key reused with a different request | Use a new key per distinct job |
| Container `unhealthy` (worker) | `HEALTHCHECK_ADDR` not pointing at `METRICS_BIND` | Set `HEALTHCHECK_ADDR=127.0.0.1:9090` for workers |
| Table keeps growing | `RETENTION_DAYS=0`, or many dead letters | Set retention; review and delete dead letters |
