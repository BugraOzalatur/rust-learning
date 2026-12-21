# Security

Input files are treated as **untrusted**: produced by other systems, possibly malformed or hostile.

| Risk | Control |
|---|---|
| Memory exhaustion by a huge NDJSON line | Reads capped at `max_record_bytes + 1`; the rest is skipped in 64 KiB chunks, never buffered (regression test) |
| Memory exhaustion by a huge CSV record | Rejected if larger than `max_record_bytes`, **but only after** the `csv` reader buffered it: a single multi-GB quoted field can still spike memory (LIMITATIONS) |
| Memory exhaustion by high cardinality | `max_groups` aborts aggregation |
| Unbounded queues | Window of `max_in_flight` batches; bounded channels |
| Malformed data producing wrong results silently | Strict typing, no implicit coercion; every reject has a line and reason |
| Integer overflow | Checked arithmetic in derivations (reject) and sums (abort) |
| Non-UTF-8 input | Rejected per field (CSV) or per line (NDJSON); never panics |
| Panics from data | Parsing paths return errors; a panic (a bug) aborts cleanly via a drop guard |
| CSV/JSON injection in output | Output is written with the `csv` writer (quoting) and serde_json (escaping): a field can't break the record structure |
| Spreadsheet formula injection (`=cmd()` in CSV opened by Excel) | **Not mitigated.** Data is written verbatim; sanitize downstream if humans open outputs in spreadsheets |
| Partial output consumed downstream | Atomic rename after fsync |
| Sensitive data in rejects | `raw` holds up to 1 KiB of the rejected record: treat the rejects file with the same classification as the input |
| Path handling | Paths come from the spec author (trusted). Input and output must differ (checked) |

No network access, no code execution from specs, no `unsafe` (workspace lint `unsafe_code = deny`).
