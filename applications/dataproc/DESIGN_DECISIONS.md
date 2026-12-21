# Design decisions

## 1. A declarative JSON spec compiled to a plan
Users describe *what*: schema, derivations, filters, aggregation. `Plan::compile` checks
everything before reading a byte: column names, operand types, literal types, operator/type
compatibility, group keys, duplicate names. It reports every problem at once. Execution then works
on resolved indices and typed literals, so the per-row path has no name lookups or type dispatch on
literals.

## 2. Strict typing with explicit nullability
A value that doesn't parse as its declared type is a reject, never a silent coercion:
- `"7"` is not an int in NDJSON;
- `4.5` is not an int;
- `NaN` and `inf` are rejected as floats;
- integer overflow is a reject.

Missing values are allowed only in `nullable` columns. Silent coercion corrupts aggregates
invisibly, whereas a reject with a line number can be fixed.

## 3. Std threads and a token window, not async or rayon
The work is CPU-bound and the I/O is local, so an async runtime would add nothing but scheduling
overhead. rayon's `par_bridge` doesn't preserve order and its `collect` is unbounded. The order-
preserving, memory-bounded pipeline needs exactly three primitives: bounded `sync_channel`s, a
counting window (mutex and condvar) and sequence numbers. The window is the design's core: a
bounded channel alone doesn't bound the reorder buffer.

## 4. Batches
Per-record channel sends would dominate the cost. Batches of `batch_rows` (default 4096) amortize
synchronization, and they keep line numbers and order trivial to track.

## 5. Single reader
CSV record boundaries require sequential parsing (quoted newlines). Parallel CSV parsing exists
(speculative chunking with quote-state resolution), but it is complex, and the measured ceiling of
the current design (~15 M records/s here) was adequate. The cost is visible in PERFORMANCE.md, and
LIMITATIONS.md says so.

## 6. Compensated float summation
Summing millions of floats naively loses small terms; Neumaier summation keeps the error near one
rounding. Integer sums accumulate in `i128` and are checked against `i64` at the end. Exact
reproducibility of float aggregates across thread counts would need per-batch partial states
merged in sequence order (more memory). The choice and its consequence are documented.

## 7. Error budget instead of fail-fast or ignore
Real data has bad rows. `max_rejects = 0` (the default) fails on the first bad record. Raising it
tolerates known noise, and every reject is still written out with its reason. Exceeding the budget
aborts without publishing the output, because a result built from too much garbage is worse than none.

## 8. Atomic output, rejects always
Write to a temporary file in the target directory, fsync it, rename it over the target, fsync the
directory. Downstream jobs never see half a file, and a failed run leaves the previous result in
place. The rejects file is published even on failure, because it explains the failure.

## 9. Bounded record size for NDJSON
`read_until` alone would buffer an arbitrarily long line. Reads are capped at `max_record_bytes + 1`,
and the rest of an oversized line is skipped in 64 KiB chunks. Found while writing SECURITY.md;
regression test `oversized_records_are_rejected_without_buffering_them`.

## 10. A profile-driven optimization, kept because it was measured
`sample` showed allocator calls next to CSV tokenizing in the reader: each `ByteRecord` grew from
empty. Pre-sizing each record from the previous one cut an 8 M-row run from ~1.49 s to ~0.50–0.56 s.
Before the change the CSV pipeline didn't scale with workers at all; after it, it reaches 3.2× with
8 workers (PERFORMANCE.md).
