# Deployment

## Image

`docker build -t rest-api .` (context: this directory). Multi-stage build: `rust:1-slim-bookworm`
compiles with a cached dependency layer, then `gcr.io/distroless/cc-debian12:nonroot` runs it.

Verified (2026-12-13): image size 23.3 MB, user `nonroot:nonroot`, `HEALTHCHECK` runs
`rest-api healthcheck` (the binary probes `/health/live` itself; there is no shell or curl), and
`docker history` contains no credentials.

## Configuration

| Variable | Default | Notes |
|---|---|---|
| `DATABASE_URL` | — (required) | Secret. Use `sslmode=verify-full` for remote databases |
| `BIND` | `0.0.0.0:8080` | |
| `DB_MAX_CONNECTIONS` | 10 | (replicas × this) must stay under PostgreSQL `max_connections` |
| `DB_ACQUIRE_TIMEOUT_SECS` | 3 | Queueing for a connection beyond this → 503 |
| `REQUEST_TIMEOUT_SECS` | 10 | Whole-request bound → 503 |
| `SESSION_TTL_HOURS` | 24 | |
| `TRUST_FORWARDED_FOR` | false | Only behind a proxy that appends `X-Forwarded-For` |
| `RATE_LIMIT_PER_SEC` | 50 | Per IP and per instance; burst 2× |
| `AUTH_RATE_LIMIT_PER_MIN` | 10 | Login and register, per IP and per instance |
| `PASSWORD_HASH_CONCURRENCY` | 4 | ~19 MiB per concurrent hash |
| `RUN_MIGRATIONS` | true | Set false when migrations run as a separate step |
| `SHUTDOWN_GRACE_SECS` | 20 | Keep below the orchestrator's kill timeout |
| `RUST_LOG` | `info,sqlx=warn,tower_http=info` | |
| `LOG_FORMAT` | JSON | `pretty` for local development |

## Rollout

1. **Migrate:** `rest-api migrate` as a job or init container (`DATABASE_URL` set). Migrations are
   additive. For breaking changes use expand → deploy → contract across two releases. sqlx holds
   a PostgreSQL advisory lock while migrating.
2. **Deploy** with `RUN_MIGRATIONS=false`, liveness `/health/live` and readiness `/health/ready`.
3. **Admin:** `rest-api promote <email>` (one-off command; there is no API for it).

Kubernetes probe sketch:

```yaml
livenessProbe:  { httpGet: { path: /health/live,  port: 8080 }, periodSeconds: 10 }
readinessProbe: { httpGet: { path: /health/ready, port: 8080 }, periodSeconds: 5, failureThreshold: 2 }
terminationGracePeriodSeconds: 30   # > SHUTDOWN_GRACE_SECS
```

## Shutdown

On SIGTERM: readiness → 503, stop accepting, finish in-flight requests (≤ `SHUTDOWN_GRACE_SECS`),
close the pool, exit 0. Verified with `docker compose stop api`: exit code 0 in 0.37 s with no
requests in flight; logs show `shutdown requested: draining` then `stopped`.

## Local stack

`docker compose up --build` starts PostgreSQL (with a `pg_isready` healthcheck) and the API, which
waits for a healthy database. The database password in `compose.yaml` is a local placeholder.

## Operations

- Logs: JSON lines on stdout, one span per request with `request_id`, `method`, `path`, `status`, `latency`.
- Expired sessions are deleted per user at login. For tables with many inactive users, schedule
  `DELETE FROM sessions WHERE expires_at < now()` (indexed).
- Backups: standard PostgreSQL tooling (`pg_dump` or PITR); the app keeps no other state.
