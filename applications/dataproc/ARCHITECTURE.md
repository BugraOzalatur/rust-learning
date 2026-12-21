# Architecture

## Pipeline

```text
            ┌── window: max_in_flight tokens ─────────────────────────────────────────┐
            ▼                                                                          │
 reader ──batch(seq)──▶ [work queue, bounded] ──▶ worker × N ──done(seq)──▶ [result queue] ──▶ writer
 (1 thread)                                       parse, derive,              (bounded)     (calling thread)
  CSV tokenize / NDJSON line split                filter, serialize                         reorder by seq,
                                                  or partial aggregate                      write, return token
```

| Stage | Work | Module |
|---|---|---|
| Plan | Validate the spec, resolve names to indices, type every literal, list *all* problems | `plan.rs` |
| Reader | CSV: tokenize records (`csv` crate). NDJSON: split lines (bounded by `max_record_bytes`). Group into batches of `batch_rows`; take a window token per batch | `engine.rs` |
| Workers | Typed parse, derive, filter; then either serialize the batch's rows (row mode) or fold them into a per-worker hash map (aggregate mode). Rejects are recorded with line and reason | `engine.rs`, `plan.rs` |
| Writer | Reorder batches by sequence number, append rows and rejects in input order, return tokens | `engine.rs` |
| Finish | Aggregate mode: merge per-worker maps, sort by key, serialize. Then fsync the temporary file, rename it over the target, fsync the directory | `engine.rs` |

Why the reader tokenizes CSV itself: RFC 4180 fields may contain quoted newlines, so record
boundaries can't be found without parsing from the start. NDJSON boundaries are just newlines, so
the expensive part (JSON parsing) runs in the workers. PERFORMANCE.md shows the consequence: NDJSON
scales almost linearly, CSV until the single tokenizer saturates.

## Memory bound and backpressure

A batch holds a window token from the moment the reader creates it until the writer has written
it. With at most `max_in_flight` tokens:

```text
memory ≈ max_in_flight × batch_rows × (raw record + parsed row) + per-worker aggregation state + buffers
```

The bound holds even when one batch is slow: later batches finished by other workers wait in the
writer's reorder buffer, but they still hold tokens, so the reader stops instead of running ahead.
Measured peak RSS was 11–24 MiB for every input size tested (77, 176 and 311 MiB). The
`peak_in_flight` statistic shows how full the window got, and the `backpressure_ms` statistic shows
how long the reader waited for it. High backpressure means the workers or the writer are the bottleneck.

Aggregate state is proportional to the number of distinct groups per worker. `max_groups` aborts
the run before that becomes a memory problem; there is no spill to disk.

## Ordering and determinism

- **Row mode.** Output and rejects are in input order and byte-identical for any `workers`,
  `batch_rows` and `max_in_flight`. A test compares runs with 1 and 8 workers byte for byte, and a
  property test checks random configurations.
- **Aggregate mode.** Groups are sorted by key. Integer sums, counts, min and max are exact.
  Float sums and means use Neumaier-compensated summation, but partial sums from different workers
  are merged in a scheduling-dependent order, so the last bits can differ between runs with more
  than one worker (tested to agree with a reference within 1e-9 relative).

## Failure handling

| Failure | Handling |
|---|---|
| Bad record (type, missing field, wrong field count, invalid JSON, invalid UTF-8, overflow, division by zero, over `max_record_bytes`) | Rejected with line number and reason, appended to `rejects_path`, counted |
| Rejects exceed `max_rejects` | Abort: the reader stops, in-flight batches drain, the output is **not** published, the rejects file **is** |
| Unreadable input, missing CSV columns | Fails before any processing |
| I/O error while reading or writing | Abort; the output is not published |
| Too many groups | Abort |
| Integer sum overflows `i64` when the result is produced | Abort with a message naming the problem |
| Worker panic (a bug) | Drop guard aborts the pipeline so no thread waits forever; `WorkerPanic` error |
| Process killed | The temporary file in the output directory is left behind (named `.tmp*`); the previous output is untouched |

Output publication is atomic: readers of the output path see either the previous file or the
complete new one, never a partial file.

## Threads, not async

All work is CPU-bound or local file I/O, so std threads with bounded `sync_channel`s and a condvar
window are simpler and faster than an async runtime (see DESIGN_DECISIONS.md). Scoped threads
(`std::thread::scope`) let workers borrow the plan without `Arc`.
