# Spec and CLI reference

## CLI

| Command | Purpose |
|---|---|
| `dproc check SPEC` | Validate and print a summary; exit 1 with every problem listed |
| `dproc run SPEC [--workers N] [--stats FILE]` | Run; statistics JSON on stderr (and in FILE) |
| `dproc gen --rows N [--format csv\|ndjson] --out PATH [--bad-every K] [--seed S]` | Synthetic sales data (`id,region,product,qty,price,day`) |

Exit code 0 on success, 1 on any error (message on stderr).

## Spec

Unknown fields are rejected at every level.

```json
{
  "input":  {"path": "sales.csv", "format": "csv", "delimiter": ","},
  "schema": [{"name": "qty", "type": "int", "nullable": false}, …],
  "derive": [{"name": "revenue", "op": "mul", "left": "qty", "right": "price"}],
  "filter": [{"column": "revenue", "op": "ge", "value": 100}],
  "aggregate": {"group_by": ["region"], "metrics": [{"name": "total", "fn": "sum", "column": "revenue"}], "max_groups": 1000000},
  "select": ["id", "revenue"],
  "output": {"path": "out.csv", "format": "csv"},
  "errors": {"max_rejects": 0, "rejects_path": "rejects.ndjson"},
  "execution": {"workers": 0, "batch_rows": 4096, "max_in_flight": 16, "max_record_bytes": 1048576}
}
```

| Field | Rules |
|---|---|
| `input.format` / `output.format` | `csv` (header row required on input, written on output) or `ndjson` |
| `input.delimiter` | One ASCII character (CSV only) |
| `schema[].type` | `int` (i64), `float` (finite f64), `bool` (`true`/`false`; CSV also `1`/`0`), `string` |
| `schema[].nullable` | Default false. Empty CSV fields (numbers: after trimming) or absent/null JSON keys become null; otherwise they're rejects |
| `derive[]` | `op`: `add`, `sub`, `mul`, `div`. Operands: a numeric column name or a number. Result is `int` for `add`/`sub`/`mul` on two ints (overflow → reject), else `float` (`div` by zero or a non-finite result → reject). A null operand gives null. Derivations can use earlier ones |
| `filter[]` | All must hold. `op`: `eq`, `ne`, `lt`, `le`, `gt`, `ge` (one literal of the column's type; ints and floats compare numerically; no ordering ops on bools), `in` (array), `contains` (strings), `is_null`, `not_null` (no `value`). Comparisons with null are false |
| `aggregate.group_by` | Int, bool or string columns (not float); empty list = one global group |
| `aggregate.metrics[].fn` | `count` (no column: rows; with column: non-null values), `sum` / `mean` (numeric), `min` / `max` (any type). Nulls are skipped; a sum or mean over no values is null |
| `select` | Row mode only; default all schema and derived columns in order |
| `errors.max_rejects` | Rejects allowed; one more aborts the run |
| `execution.workers` | 0 = available parallelism |
| `execution.max_in_flight` | Batches in flight (memory and backpressure) |
| `execution.max_record_bytes` | Longer records are rejected |

Output CSV writes null as an empty field and floats in Rust's shortest round-trip form (so
`10008.0` is written as `10008`); output
NDJSON writes null as `null`. Aggregate output columns are `group_by` followed by the metric names,
one row per group, sorted by key.

## Statistics (stderr JSON)

`records_read`, `records_rejected`, `records_filtered`, `rows_out` (rows or groups), `bytes_read`,
`batches`, `workers`, `elapsed_ms`, `read_ms` (reader working), `backpressure_ms` (reader waiting
for the window), `process_ms` (sum over workers), `write_ms`, `peak_in_flight`.
`records_read = records_rejected + records_filtered + rows_out` in row mode.

## Rejects file (NDJSON)

From running `examples/revenue_by_region.json` on `dproc gen --rows 2000000 --bad-every 10007` output:

```json
{"line":10008,"reason":"column \"price\": missing value","raw":"10007,north,p0913,10,,2026-01-17"}
{"line":20015,"reason":"expected 6 fields, found 3","raw":"20014,north,p0847"}
```

`line` is the 1-based line where the record starts (CSV records with quoted newlines span
several). `raw` is truncated to 1 KiB (256 bytes for oversized records).
