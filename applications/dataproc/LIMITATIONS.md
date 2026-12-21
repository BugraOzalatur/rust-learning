# Limitations

**Status:** a demonstration of production practices. Verified by tests, an independent reference
implementation, a property test, benchmarks and a profile on one machine. Not run on real
production data.

- **Single CSV tokenizer:** CSV throughput is capped at ~15 M records/s on the test machine.
- **CSV record size:** `max_record_bytes` is enforced after the `csv` reader buffered the record,
  so one enormous quoted field can still spike memory. NDJSON is protected.
- **No spill to disk:** aggregation state must fit in memory (guarded by `max_groups`). No sorting
  of rows, joins, windows or distinct counts.
- **Expression language:** binary arithmetic and conjunctive filters only; no OR, functions,
  casts or string manipulation.
- **Float aggregates** are not bit-reproducible across worker counts.
- **No compression** (gzip/zstd) or remote inputs (S3/HTTP); local files only.
- **No checkpoint/resume:** a failed run restarts from the beginning (outputs are atomic, so it's safe).
- **No streaming to stdout** or from stdin: the output must be a file for atomic publication.
- **Spreadsheet formula injection** is not mitigated (SECURITY.md).
- Measured on Apple M5 with a warm page cache; other environments will differ.
