# Deployment

## Image

`docker build -t job-queue .`: a multi-stage build (rust:1-slim-bookworm → distroless
cc-debian12:nonroot). One image runs both roles: `jobs api` and `jobs worker`. Verified 2026-12-13:
23 MB, user `nonroot:nonroot`, no credentials in `docker history`. `HEALTHCHECK` runs
`jobs healthcheck` against `HEALTHCHECK_ADDR`: `127.0.0.1:8080` for the API, `127.0.0.1:9090` for workers.

## Topology

- **API**: stateless, any number of replicas behind a load balancer. Applies migrations at startup
  unless `RUN_MIGRATIONS=false`; with several replicas, run `jobs migrate` as a deploy step instead.
- **Workers**: any number of replicas, each with a unique id (hostname + random suffix, generated at
  start). Different deployments can serve different queues (`QUEUES=emails,default`); the first
  queue listed takes precedence.
- **PostgreSQL** 13+ (`gen_random_uuid()` is built in from 13). Tested with 17.

## Configuration

Common: `DATABASE_URL` (secret), `DB_MAX_CONNECTIONS` (10), `DB_ACQUIRE_TIMEOUT_SECS` (3),
`RUST_LOG` (`info,sqlx=warn`), `LOG_FORMAT` (JSON; `pretty` for local).

| API | Default | |
|---|---|---|
| `BIND` | `0.0.0.0:8080` | |
| `API_TOKEN` | unset | Bearer token for `/v1/*` (secret) |
| `REQUEST_TIMEOUT_SECS` | 10 | |
| `RUN_MIGRATIONS` | true | |
| `SHUTDOWN_GRACE_SECS` | 20 | |

| Worker | Default | |
|---|---|---|
| `QUEUES` | `default` | Comma-separated, precedence order |
| `CONCURRENCY` | 8 | Slots |
| `LEASE_SECS` | 30 | ≥ 3. Crash recovery takes up to lease + reap interval |
| `POLL_INTERVAL_MS` | 1000 | Fallback when no notification arrives |
| `REAP_INTERVAL_SECS` | 5 | |
| `JOB_TIMEOUT_SECS` | 300 | Hard bound per attempt |
| `RETRY_BASE_MS` / `RETRY_MAX_SECS` | 1000 / 300 | Backoff caps |
| `SHUTDOWN_GRACE_SECS` | 20 | Keep below the orchestrator's kill timeout minus ~2 s |
| `RETENTION_DAYS` | 7 | 0 = keep finished jobs forever |
| `METRICS_BIND` | `0.0.0.0:9090` | `/health/*`, `/metrics` |

## Shutdown

**Worker**, on SIGTERM:
1. Readiness turns 503.
2. It stops claiming.
3. In-flight jobs get `SHUTDOWN_GRACE_SECS` to finish.
4. The rest are cancelled. Cooperative handlers return within 1 s; others are aborted.
5. Everything it still holds is released (`queued`, attempt given back).
6. It exits 0.

Verified with `docker compose stop worker` (grace 15 s, 6 jobs of 4 s and 2 of 60 s in flight): the
6 succeeded, the 2 were released with `attempts = 0`, exit 0 after 16 s.

**API**: readiness 503, finish in-flight requests within the grace period, exit.

Kubernetes sketch:

```yaml
terminationGracePeriodSeconds: 30          # > SHUTDOWN_GRACE_SECS
livenessProbe:  { httpGet: { path: /health/live,  port: 9090 } }   # worker
readinessProbe: { httpGet: { path: /health/ready, port: 9090 } }
```

## Observability

- Logs: JSON lines. Job events (`job succeeded`, `attempt failed; will retry`, `job dead-lettered`,
  `expired lease reaped`, `lease lost; result discarded`) carry the job id, kind and attempt.
- Alert on: `jobs_queue_jobs{status="dead"}` increasing; `jobs_queue_oldest_ready_seconds` above
  your latency objective (backlog); `rate(jobs_worker_reaped_total)` > 0 (crashing workers);
  `rate(jobs_worker_fenced_writes_total)` > 0 (leases too short for the handlers or the database);
  `rate(jobs_worker_db_errors_total)`.

## Operations

- Dead letters: `GET /v1/jobs?status=dead`, fix the cause, then `POST /v1/jobs/{id}/retry`, or `DELETE`.
- Pause a queue: scale its workers to 0. Jobs wait as `queued`.
- Drain before a schema change: stop workers gracefully, then check `running` is 0.
- Backups: the queue is ordinary PostgreSQL data. After a restore, `running` rows are reaped normally.
