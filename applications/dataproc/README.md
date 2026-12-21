# dataproc: production application C

A streaming, parallel data processing engine. A JSON spec describes the pipeline:

```text
read CSV | NDJSON → parse with a typed schema → derive → filter → aggregate | select → write CSV | NDJSON
```

The engine runs it with bounded memory (11–24 MiB peak RSS measured on 77–311 MiB inputs), a
reject budget with a rejects file, output that is identical for any degree of parallelism, and
atomic publication of the result.

**Status:** a demonstration of production practices, verified as listed in [TESTING.md](TESTING.md).
It has not processed real production data.

```bash
cargo run --release -p dataproc -- gen --rows 2000000 --out sales.csv --bad-every 10007
cargo run --release -p dataproc -- check applications/dataproc/examples/revenue_by_region.json
cargo run --release -p dataproc -- run applications/dataproc/examples/revenue_by_region.json --stats stats.json
```

`run` prints statistics as JSON (records read/rejected/filtered, per-stage time, backpressure,
peak batches in flight). Paths in a spec are relative to the working directory. Example specs:
[`examples/revenue_by_region.json`](examples/revenue_by_region.json) (CSV → aggregate → CSV),
[`examples/large_orders.json`](examples/large_orders.json) (NDJSON → filter/project → NDJSON).

Part of the handbook's root workspace (`cargo test -p dataproc`).

| Document | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Threads, queues, token window, ordering, memory bound, failure handling |
| [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) | Why threads not async, the token window, strict typing, compensated sums, … |
| [API.md](API.md) | Spec reference (every field), CLI, statistics, rejects format |
| [PERFORMANCE.md](PERFORMANCE.md) | Throughput, scaling, memory, profile, the optimization it led to |
| [SECURITY.md](SECURITY.md) | Untrusted input handling |
| [DEPLOYMENT.md](DEPLOYMENT.md) | Running in batch jobs, sizing, exit codes |
| [TESTING.md](TESTING.md) | Tests and verification record |
| [TROUBLESHOOTING.md](TROUBLESHOOTING.md) | Symptoms → causes → fixes |
| [LIMITATIONS.md](LIMITATIONS.md) | What this does not do |
