# API

Contract: [`openapi.json`](openapi.json), also served at `GET /openapi.json`. When `API_TOKEN` is
set, `/v1/*` requires `Authorization: Bearer <token>`. Probes, `/metrics` and the spec stay open:
keep them on the private network. Responses carry `x-request-id`.

| Method | Path | Success | Notes |
|---|---|---|---|
| POST | `/v1/jobs` | 201 Job (+ `Location`) / 200 replay | Body: `kind` (required), `queue` (default `default`), `payload`, `priority` (−100..100), `max_attempts` (1..100, default 5), `run_at`. Header `Idempotency-Key` (optional) |
| GET | `/v1/jobs` | 200 Page | `queue`, `status`, `limit` (1..200, default 50), `cursor`; newest first |
| GET | `/v1/jobs/{id}` | 200 Job | |
| DELETE | `/v1/jobs/{id}` | 204 | Finished jobs only (409 otherwise) |
| POST | `/v1/jobs/{id}/cancel` | 200 cancelled / 202 requested | 409 if already finished |
| POST | `/v1/jobs/{id}/retry` | 200 Job | Dead or cancelled only; resets `attempts` to 0 |
| GET | `/v1/stats` | 200 | `{counts: [{queue, status, count}], oldest_ready_seconds: {queue: s}}` |
| GET | `/metrics` | 200 | `jobs_queue_jobs{queue,status}`, `jobs_queue_oldest_ready_seconds{queue}` |
| GET | `/health/live`, `/health/ready` | 200 / 503 | Ready = database reachable and not shutting down |

Workers expose their own `/health/live`, `/health/ready` (503 while draining) and `/metrics`
(`jobs_worker_*_total` counters, `jobs_worker_in_flight`, `jobs_worker_job_duration_seconds`
histogram) on `METRICS_BIND` (default `:9090`).

## Job fields worth knowing

| Field | Meaning |
|---|---|
| `status` | `queued`, `running`, `succeeded`, `cancelled`, `dead`. A retry waiting for its backoff is `queued` with a future `run_at` |
| `attempts` | Claims so far. `attempts > 1` on a succeeded job means it ran more than once |
| `last_error` | Most recent failure; kept after a later success, as history |
| `locked_by`, `lease_until` | Owner and lease while running |
| `cancel_requested` | Cancel arrived while running; the worker acts at its next heartbeat |

## Idempotent submission

```bash
curl -XPOST localhost:8080/v1/jobs -H 'idempotency-key: invoice-981' \
     -H 'content-type: application/json' -d '{"kind":"echo","payload":{"invoice":981}}'   # 201
# same request again (e.g. the client timed out and retried)                              → 200, same job
# same key, different kind or payload                                                      → 409
```

Keys are unique per queue and kept as long as the job row exists (purged with it after `RETENTION_DAYS`).

## Errors

`{"error": {"code", "message", "fields"?}}` with codes `invalid_request` (400), `unauthorized`
(401), `not_found` (404), `conflict` (409), `payload_too_large` (413, body > 256 KiB),
`validation_failed` (422, every failing field listed), `unavailable` (503), `internal` (500, details only in logs).
