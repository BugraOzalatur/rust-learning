# Deployment

`dproc` is a batch CLI: run it from a scheduler (cron, Kubernetes Job, Airflow task) with a
spec file.

```bash
cargo build --release -p dataproc       # target/release/dproc, static except libc
dproc check /etc/pipelines/daily.json   # in CI, for every spec change
dproc run /etc/pipelines/daily.json --stats /var/log/pipelines/daily-$(date +%F).json
```

## Operational contract

- **Exit code** 0 = output published; 1 = failure (stderr says why). Schedulers should alert on 1.
- **Idempotent re-runs**: the same spec and input produce the same output (bit-identical in row
  mode; float aggregates may differ in the last bits). The output is replaced atomically, so
  re-running after a failure is safe.
- **Stale temporary files**: a killed process leaves `.tmp*` files in the output directory.
  Clean them up in the job wrapper (e.g. older than a day).
- **Statistics**: ship `--stats` files to your log system. Alert when the share of
  `records_rejected` changes or `elapsed_ms` trends up.

## Sizing

| Resource | Guidance |
|---|---|
| CPU | `workers` = cores for NDJSON; CSV gains little beyond 4 (PERFORMANCE.md) |
| Memory | ~25 MiB with defaults in row mode; plus groups × (key + accumulators) in aggregate mode. Set a container limit with headroom; cap `max_groups` to match |
| Disk | Output size + the same again for the temporary file in the output directory (same filesystem, so the rename is atomic) |

## Container

A container is only useful as a packaging format here. If needed, reuse the multi-stage,
distroless, non-root pattern of `applications/rest-api/Dockerfile` with `dproc` as the entrypoint
and mount input and output directories. No such image is built or verified in this repository.
