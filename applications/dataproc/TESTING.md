# Testing

```bash
cargo test -p dataproc      # 9 unit + 9 integration (incl. a 48-case property test)
```

| Test | Proves |
|---|---|
| unit `value` | Strict CSV/JSON conversion: trimming, NaN/inf, i64 overflow, nullability, UTF-8 |
| unit `plan` | All spec problems reported at once; derive typing, overflow and division by zero; SQL null semantics in filters; aggregates merge across partitions, skip nulls, detect `i64` overflow; compensated sum beats naive summation |
| unit `synth` | Deterministic generator |
| `row_output_matches_the_reference_for_any_parallelism` | 20 000 rows: 1 worker / batch 4096 vs 8 workers / batch 7 / window 3 give byte-identical output and rejects; output equals an independent reference; counters add up; window bound respected |
| `aggregation_matches_the_reference_for_csv_and_ndjson_input` | 50 000 rows, CSV and NDJSON: counts and int sums exact, float sum/mean within 1e-9, min/max exact, sorted groups |
| `reject_budget_aborts_without_touching_the_previous_output` | Over budget: error names the rejects file; previous output intact; rejects written with line and reason; no temp files left |
| `quoting_line_numbers_and_reasons_survive_the_round_trip` | Quoted commas, newlines and quotes round-trip; line numbers account for embedded newlines; field-count and missing-value reasons |
| `input_problems_fail_fast_and_spec_problems_are_listed` | Missing CSV columns and files fail before processing; 5 spec problems listed at once; unknown spec fields rejected |
| `oversized_records_are_rejected_without_buffering_them` | **Regression:** a 200 KB line and an unterminated 5 KB last line are rejected under a 1 KiB limit; byte accounting exact |
| `group_cardinality_guard_aborts` | `max_groups` aborts without output |
| `ndjson_output_is_valid_json_per_line` | Each line parses; projection and order preserved |
| `parallel_output_equals_sequential_semantics` (proptest) | Random rows (with commas and quotes), workers 1–5, batch 1–8, window 1–4: output equals a sequential filter |

## Verification record (2026-12-13)

| Check | Result |
|---|---|
| `cargo test -p dataproc` | 18 passed (3 consecutive runs before the size guard, again after it) |
| Root gate (fmt, clippy, workspace tests, doc, deny, MSRV) | see the handbook VERIFICATION.md |
| Benchmarks and profile | PERFORMANCE.md |

## Not covered

Fuzzing (a 60-second libFuzzer run of the CSV path found no crashes, but the target was removed and is not in the repository); multi-GB inputs (the
largest tested was 311 MiB); behaviour on network filesystems (rename atomicity depends on the filesystem).
