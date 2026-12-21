# Data Engineering

## Where Rust fits

ETL jobs, stream processors, query engines and file-format tooling where throughput per core and
predictable memory matter. Much of the modern columnar ecosystem is written in Rust (Polars,
DataFusion, the Arrow implementation).

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Role | Status |
|---|---|---|---|
| `csv` | 1.4.0 | Fast, correct CSV reading and writing | *used here* (dataproc) |
| `serde_json` | 1.0.157 | JSON | *used here* |
| `rayon` | 1.12.0 | Data parallelism | *used here* (examples/concurrency) |
| `polars` | 0.55.2 | DataFrame library, lazy query optimization | orientation |
| `arrow` | 60.2.0 | Apache Arrow columnar memory format | orientation |
| `datafusion` | 56.0.0 | SQL query engine on Arrow | orientation |

Recommendation: for analytical queries over columnar data, use Polars or DataFusion instead of
writing an engine. Write your own pipeline (as in dataproc) when you need streaming with strict
memory bounds, custom error budgets, or row-level control.

## Projects in this repository

| Project | Shows |
|---|---|
| [`applications/dataproc`](../../applications/dataproc) | Production application C: CSV/NDJSON streaming, typed schema, derive/filter/aggregate, order-preserving parallelism with a token window, reject budget, atomic output; benchmarked (up to 15.6 M records/s) and profiled |
| [`applications/dataflow`](../../applications/dataflow) | Parallel staged pipeline with ordered output, bounded memory and fail-fast errors |
| [`applications/log-analyzer`](../../applications/log-analyzer) | Streaming log analysis with bounded memory, parallel files |
| [`applications/search-engine`](../../applications/search-engine) | Inverted index and BM25 ranking |

## Engineering rules (from dataproc's measurements)

1. **Stream, don't load.** dataproc's peak memory stayed at 11–24 MiB for inputs from 77 to 311 MiB.
2. **Bound the work in flight,** including reorder buffers. A bounded channel alone isn't enough
   when output must stay in order ([dataproc ARCHITECTURE](../../applications/dataproc/ARCHITECTURE.md)).
3. **Measure where time goes** before parallelizing: CSV tokenizing is sequential and capped
   throughput; NDJSON split cheaply and scaled 4.9× on 8 workers.
4. **Bad data is normal.** Strict typing, rejects with line numbers and reasons, an explicit
   budget; never silent coercion.
5. **Floats:** compensated summation for large sums; know that parallel merge order changes the
   last bits.
6. **Atomic outputs** so downstream jobs never read half a file.
