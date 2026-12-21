# log-analyzer (intermediate)

```bash
cargo run -q --release -p log-analyzer --bin logan -- /var/log/nginx/access.log* --top 10
zcat access.log.gz | cargo run -q -p log-analyzer --bin logan -- --json
```

Input: Combined Log Format, optionally ending with a request time in seconds (nginx `$request_time`).

| Design point | Why |
|---|---|
| `LogLine<'a>` borrows from the line | No allocation per parsed line |
| One reused `Vec<u8>` buffer with `read_until` | No allocation per read line; invalid UTF-8 → malformed, not fatal |
| Fixed log-scale histogram for latency | Constant memory; percentiles within one bucket (≤ 12.5% relative error, the tests check this bound) |
| Counters capped at 10 000 keys, overflow into `(other)` | Bounded memory against high-cardinality or hostile logs |
| `Stats::merge` + Rayon `try_reduce` | Files analysed in parallel; a property test checks split + merge = whole |
| Seconds parsed as integer micros | No float rounding in input parsing |

Complexity: O(lines) time; memory O(distinct keys ≤ 4 × 10 000) + 4 KiB histogram.

Failure modes: wrong format → counted as malformed with the first 5 line numbers shown; a
single huge line is read whole (no line-length limit, see exercises).

Exercises: add a max line length; time-window filters (`--since`); a `--follow` mode on a growing file.
