# Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| `invalid pipeline spec:` followed by a list | Spec errors, all listed | Fix each; `dproc check` in CI |
| `input: CSV header lacks column(s): …` | Schema names don't match the header (case-sensitive) | Rename in the schema |
| `more than N records rejected; see rejects.ndjson` | Bad data beyond the budget | Read the reasons; fix the producer or raise `max_rejects` deliberately |
| Every row rejected with `expected N fields, found M` | Wrong `delimiter` | Set `input.delimiter` |
| `column "x": expected Int, got "1.0"` | Producer writes integers as floats | Declare `float`, or fix the producer |
| `record is … bytes, more than max_record_bytes` | Very long records (or a file that isn't NDJSON) | Raise `max_record_bytes` if legitimate |
| `more than N distinct groups` | High-cardinality key | Raise `max_groups` (memory!), or pre-aggregate |
| `aggregate: integer sum overflows i64` | Sum beyond ±9.2e18 | Sum a float column (derive one) |
| Slow, `backpressure_ms` high | Workers saturated | More `workers` |
| Slow, `backpressure_ms` ≈ 0, `read_ms` ≈ `elapsed_ms` | Reader-bound (CSV tokenizing, slow disk) | Faster storage; NDJSON input parallelizes better |
| Float totals differ in the last digits between runs | Merge order of per-worker partial sums | Expected; use 1 worker for bit-exact float aggregates |
| `.tmp*` files in the output directory | A run was killed | Delete them |
