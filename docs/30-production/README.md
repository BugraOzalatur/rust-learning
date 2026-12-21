# Production Engineering

## Overview

A service is production-ready when you can **see** what it does, it **degrades predictably** under
overload and failure, and someone who didn't write it can **operate** it. Rust helps with the
second part (no GC pauses, predictable memory, explicit errors), but observability, limits and
operational design are engineering work in any language. This chapter covers them with code from
`crates/telemetry` and the three production applications.

## Observability: logs, metrics, traces

| Signal | Answers | Cost | Rust tooling |
|---|---|---|---|
| **Logs** (structured events) | What happened to *this* request? | Per event; high volume | `tracing` + `tracing-subscriber` |
| **Metrics** (aggregated numbers) | How is the *whole* system doing? Alerting | Constant per series | Prometheus text format; `metrics`, `prometheus` or `opentelemetry` crates |
| **Traces** (causal spans across services) | Where did the time go across services? | Per sampled request | `tracing` spans + `tracing-opentelemetry` |

`tracing` covers logs and in-process spans with one API: an event logged inside a span carries the
span's fields. That's how one `request_id` reaches every log line of a request without being passed
around.

### Structured logging setup

One function configures logging for the whole process: JSON lines for collectors, a compact format
for terminals, and the filter from `RUST_LOG`. Building the subscriber separately from installing
it makes it testable (`crates/telemetry/src/logging.rs`):

```rust,ignore
{{#include ../../crates/telemetry/src/logging.rs:subscriber}}
```

The test in `crates/telemetry/tests/logging.rs` checks what a collector would receive: one JSON
object per line; event fields at the top level; the span's `request_id` on the line; debug events
filtered; and a `Redacted` password printed as `[REDACTED]`.

Logging rules (*recommendation*, applied in this repo):

- Log **events with fields**, not formatted sentences: `info!(job_id = %id, attempt, "job failed")`.
  Fields can be queried; sentences have to be parsed.
- Levels: `error` = someone must act; `warn` = degraded but handled; `info` = lifecycle and
  per-request summaries; `debug`/`trace` = development. An `error` that nobody acts on trains people
  to ignore errors.
- Never log secrets, tokens, full request bodies, `Authorization` headers or query strings (they can
  carry personal data). rest-api logs the path, never the query.
- Log an error **once**, where it's handled, with its cause chain. Logging at every layer that
  passes it up produces five lines for one failure.

### Request context: the middleware stack

rest-api assigns or propagates an `x-request-id`, opens a span per request with method, path and id,
logs one line per response, and applies the limits (`applications/rest-api/src/lib.rs`):

```rust,ignore
{{#include ../../applications/rest-api/src/lib.rs:middleware}}
```

Layers apply bottom-up for requests: the id is set first, so the trace span can read it; the
response gets the same id back, so a client can quote it in a support ticket.

### Metrics

Use the **RED** method for request-driven services (Rate, Errors, Duration) and **USE** for
resources (Utilization, Saturation, Errors). Duration is a histogram, never an average: averages
hide the tail that users feel. A minimal lock-free histogram with Prometheus output
(`crates/telemetry/src/histogram.rs`):

```rust,ignore
{{#include ../../crates/telemetry/src/histogram.rs:histogram}}
```

Its tests pin the exact exposition format, including inclusive bucket bounds, and check that 80 000
observations from 8 threads are all counted.

Metric hygiene:
- **Cardinality is the cost driver.** Every distinct label combination is a separate series.
  Never use user ids, request ids, raw paths or error messages as labels. Use route templates
  (`/v1/tasks/{id}`) and error *kinds*. `applications/metrics-collector` enforces a cardinality
  limit for this reason.
- Counters only go up (`_total`); rates are computed by the query (`rate(x_total[5m])`).
- Export the queue depth, in-flight count and saturation of every bounded resource. Those are
  the early warnings. job-queue exports `jobs_worker_in_flight` and a job duration histogram.

### Distributed traces

Inside one process, `tracing` spans already give timing and causality. Across services, propagate
the W3C `traceparent` header and export spans with `tracing-opentelemetry` to a collector. That's
not implemented in this repository (single-service applications). A request id in logs is the
cheap first step, and it's implemented.

## Health checks

| Probe | Question | Must not depend on | rest-api |
|---|---|---|---|
| Liveness | Is the process stuck? Restart it? | External dependencies: a database outage would restart every replica in a loop | `/health/live`: always 200 while serving |
| Readiness | Should it receive traffic now? | Slow checks (bound them with a timeout) | `/health/ready`: 503 during shutdown or when `SELECT 1` fails within 1 s |

The Docker `HEALTHCHECK` in the production images calls the liveness check through the binary itself
(`rest-api healthcheck`), so the image doesn't need curl.

## Degrading predictably

Every production incident involving overload comes down to an unbounded resource somewhere. The
rules from AGENTS.md, and where they're applied:

| Rule | Mechanism | Example |
|---|---|---|
| Bounded queues | `mpsc::channel(n)`, `sync_channel(n)` | everywhere; dataproc's token window bounds memory to ~11–24 MiB on 311 MiB input |
| Bounded concurrency | `Semaphore`, `JoinSet` with a limit | rest-api password hashing; reverse-proxy concurrency limit |
| Timeouts on every network call | `tokio::time::timeout`, client and server timeouts | rest-api request timeout (503), pool acquire timeout, readiness check |
| Retries: budget, backoff, jitter, idempotent only | full-jitter exponential backoff | job-queue, notifier, [async patterns](../09-async-programming/patterns.md) |
| Load shedding | Rate limits with `Retry-After`; 503 when saturated | rest-api: per-IP limits → 429 |
| Backpressure instead of buffering | Block or reject the producer | dataproc `backpressure_ms` statistic shows it working |

A service that rejects fast under overload recovers when the load drops. One that queues
everything runs out of memory or serves only timed-out requests.

## Graceful shutdown

Orchestrators send SIGTERM, wait a grace period, then SIGKILL. The sequence: mark not ready → stop
accepting → finish in-flight work up to a deadline → release resources → exit 0. The reusable
pattern for worker services, with cancellation checked only between jobs (`examples/async-patterns`):

```rust,ignore
{{#include ../../examples/async-patterns/src/shutdown.rs:service}}
```

Measured in this repo: job-queue workers on SIGTERM finished 6 running jobs, released 2 unstarted
claims (attempt count unchanged) and exited 0 in 16 s. After SIGKILL, the reaper requeued the 8
orphaned jobs and all 200 jobs succeeded (job-queue DEPLOYMENT.md). Design for SIGKILL anyway:
shutdown code doesn't run on a crash, a power loss or an OOM kill. Crash safety comes from leases,
idempotency and atomic writes, not from shutdown handlers.

## Delivery semantics and idempotency

Networks and crashes make "exactly once" impossible to guarantee end to end. Systems pick
**at-least-once** delivery plus **idempotent** processing:

- Clients send an idempotency key; the server stores the result under it (job-queue: replaying a
  submission returns the original job).
- Consumers deduplicate, or make effects naturally idempotent (upserts, conditional updates).
- Fencing tokens stop a worker whose lease expired from overwriting the new owner's result
  (job-queue `lease_id`; a real bug was found and fixed here, see job-queue TESTING.md).

## Configuration

- Parse and validate all configuration at startup into a typed struct; refuse to start on invalid
  values (fail fast, before taking traffic).
- Defaults safe for production (limits on); dangerous settings explicit and named for what they
  do (`TRUST_FORWARDED_FOR`).
- Log the effective configuration at startup **with secrets redacted**: it answers "what was it
  running with?" during an incident.

## Capacity planning with measurements

Plan from measured numbers on representative hardware, not guesses. Numbers measured in this
repository (Apple M5, 10 cores; details and methods in each app's PERFORMANCE.md):

| Workload | Measured | Limiting factor |
|---|---|---|
| rest-api login (Argon2id) | 233–265 logins/s | CPU: ~15–17 ms of hashing each, by design |
| rest-api list tasks | ~4.5 k requests/s | database round trips |
| job-queue, 8 workers × 8 concurrency | 7.6–9.1 k jobs/s | PostgreSQL claim/complete transactions |
| dataproc NDJSON, 8 workers | 11.2–12.0 M records/s | parsing; nearly linear with workers |
| dataproc CSV, 8 workers | 14.5–15.6 M records/s | single CSV tokenizer |

Each limiting factor points to the scaling action: more CPU for hashing, fewer round trips or
read replicas for the API, batching for the queue, NDJSON input or parallel tokenizing for dataproc.
Don't reuse these numbers for your hardware. Rerun the included load generators and benchmarks there.

## Operating: SLOs, alerts and runbooks

- **SLO:** a target for a user-visible indicator (e.g. 99.9 % of requests succeed in under 300 ms
  over 30 days). The error budget (0.1 %) decides between shipping features and reliability work.
- **Alert on symptoms** (SLO burn rate, error ratio, latency percentiles, queue age), not on causes
  (CPU 80 %). Cause metrics are for diagnosis.
- **Runbooks:** each alert links to what it means and the first steps. The TROUBLESHOOTING.md of each
  production application in this repo is written in that symptom → cause → fix form.
- **Post-incident reviews** are blameless and produce regression tests and limits, like the
  regression tests that accompany every bug fix here.

## Checklist

- [ ] JSON logs with request ids; no secrets or personal data; errors logged once with their chain
- [ ] RED metrics with histograms; saturation of every bounded resource exported; label cardinality bounded
- [ ] Liveness independent of dependencies; readiness with a bounded check; 503 during shutdown
- [ ] Every queue, pool, body, concurrency level and network call bounded or timed out
- [ ] Retries only for idempotent operations, with budget, backoff and jitter
- [ ] Graceful shutdown with a deadline; correctness doesn't depend on it (leases, idempotency, atomic writes)
- [ ] Configuration validated at startup and logged without secrets
- [ ] Capacity measured on target hardware; limiting factor known
- [ ] SLOs defined; alerts on symptoms; a runbook entry for each alert

## Related

- [Async patterns](../09-async-programming/patterns.md): timeouts, retries, cancellation, shutdown
- [Security](../19-security/README.md) · [Build and deployment](../31-devops/README.md)
- [Performance](../10-performance/README.md): profiling and measurement discipline
