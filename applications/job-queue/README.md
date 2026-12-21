# job-queue: production application B

A distributed job system on PostgreSQL. You submit jobs over HTTP; any number of worker
processes claim them (`FOR UPDATE SKIP LOCKED`), run them with bounded concurrency under renewable
leases, retry failures with capped exponential backoff and full jitter, dead-letter what can't
succeed, and give work back on shutdown. Crashed workers' jobs are recovered by a reaper.

**Delivery is at least once.** A job can run more than once, so handlers must be idempotent; see
[ARCHITECTURE.md](ARCHITECTURE.md#delivery-semantics). This is a demonstration of production practices,
verified as listed in [TESTING.md](TESTING.md); it has not run under real traffic.

```bash
docker compose up --build        # PostgreSQL + API (:8080) + 2 workers
curl -s -XPOST localhost:8080/v1/jobs -H 'content-type: application/json' \
     -H 'idempotency-key: welcome-42' -d '{"kind":"sleep","payload":{"ms":500}}'
curl -s localhost:8080/v1/jobs/<id>
curl -s localhost:8080/v1/stats
curl -s "localhost:8080/v1/jobs?status=dead"         # dead letters
curl -s -XPOST localhost:8080/v1/jobs/<id>/retry      # requeue one
```

Built-in demo kinds: `echo`, `sleep {ms}`, `flaky {fail_times}`, `fail`, `sha256 {data, rounds}`.
Applications register their own handlers with `Registry::register` (see `src/handlers.rs`).

Standalone workspace (handbook D-026). From this directory:

```bash
cargo test                                   # 13 integration tests need Docker; SKIP_DOCKER_TESTS=1 opts out
cargo run --release --example throughput     # queue overhead measurement
```

| Document | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Lifecycle, claim/lease/fencing, delivery semantics, crash recovery |
| [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) | Why PostgreSQL, leases with fencing tokens, full jitter, … |
| [API.md](API.md) | Endpoints, idempotency, cancellation, errors ([`openapi.json`](openapi.json)) |
| [PERFORMANCE.md](PERFORMANCE.md) | Measured throughput; capacity and tuning |
| [SECURITY.md](SECURITY.md) | Threat model and controls |
| [DEPLOYMENT.md](DEPLOYMENT.md) | Image, configuration, scaling, shutdown, observability |
| [TESTING.md](TESTING.md) | What is tested; fault injection; verification record |
| [TROUBLESHOOTING.md](TROUBLESHOOTING.md) | Symptoms → causes → fixes |
| [LIMITATIONS.md](LIMITATIONS.md) | What this does not do |
