# metrics-collector (advanced): real-time metrics collector

StatsD-style UDP ingest → sharded aggregation → Prometheus text at `/metrics`.

```bash
cargo run -q --release -p metrics-collector --bin collectord -- --udp 127.0.0.1:8125 --http 127.0.0.1:9102 --flush-secs 10
echo -n "api.requests:1|c|#route:/users" | nc -u -w0 127.0.0.1 8125
echo -n "api.latency:12.5|ms|#route:/users" | nc -u -w0 127.0.0.1 8125
curl -s 127.0.0.1:9102/metrics       # updated every flush
```

Line format: `name:value|c|g|ms|h[|@rate][|#tag:value,...]`. Counters with `@0.1` count ×10.

## Architecture and algorithms

```text
UDP datagram ─▶ split lines ─▶ parse (zero-copy, validated) ─▶ shard = hash(name) ─▶ Mutex<Aggregator>
flush timer ─▶ render every shard (resets histogram windows) ─▶ Exporter (Arc<str>) ◀─ GET /metrics
```

| Part | Design | Cost |
|---|---|---|
| Parser | Borrowed `&str` slices; rejects NaN/∞, negative counters or timings, rates outside (0, 1], > 16 tags, oversized names | O(line) |
| Series identity | Sanitized name + sorted, escaped labels; all series of a name in one shard | O(tags log tags) + allocations |
| Counter / gauge | Cumulative sum / last value | O(1) |
| Histogram | Bucket = top 16 bits of the `f64` (exponent + 4 mantissa bits) → 16 buckets per power of two in a `BTreeMap`; exact min/max/sum | record O(log B), quantile O(B); B = buckets touched |
| Quantile accuracy | Midpoint of the bucket: ≤ 1/32 ≈ 3.1 % relative error; rank 1 and rank n are exact (tracked min and max) | property-tested over 1e-3…1e9 |
| Cardinality limit | `max_series` (split per shard); new series beyond it are dropped and counted; existing ones keep updating | bounds memory |
| Kind conflicts | A name keeps its first kind; mismatches are dropped and counted, so the export never has two `# TYPE` lines for one name | — |
| Export | Text format 0.0.4: name sanitization (`api.v2/x` → `api_v2_x`), label escaping (`\\`, `\"`, `\n`), reserved `__` labels renamed. Scrapes read the last flush; they never trigger one | — |

**Semantics:** counters are cumulative since start, gauges are the last value, and histograms export as
`summary` with p50/p90/p99 over the last window plus cumulative `_sum`/`_count`. Self-metrics:
`collector_packets`, `collector_lines`, `collector_dropped{reason=parse|cardinality|kind_conflict}`, `collector_series`.

**Memory:** about `max_series × (key strings + series state)`; a histogram's state is bounded by distinct
buckets (≤ 2¹⁵, typically tens). One 64 KiB receive buffer.

## Measurements

`cargo run --release -p metrics-collector --example throughput`: Apple M5 (10 cores), rustc 1.100.1.
2 M lines in 20-line datagrams over 1 000 series (mixed kinds). Two runs:

| Configuration | Run 1 (lines/s) | Run 2 (lines/s) |
|---|---|---|
| 1 thread, 1 shard | 2 989 432 | 2 526 465 |
| 10 threads, 1 shard | 705 912 | 690 145 |
| 10 threads, 16 shards | 3 431 751 | 3 392 933 |

| UDP burst (one sender, one receive loop, loopback) | Run 1 | Run 2 |
|---|---|---|
| 100 000 datagrams sent in | 292 ms | 286 ms |
| received | 31 674 (**68.3 % lost**) | 30 271 (**69.7 % lost**) |

What this shows:

- **One lock across 10 threads is about 4× slower than one thread.** Contention costs more than parallelism gains. Sharding fixes it, but 16 shards only reach about 1.2–1.4× a single thread.
- *Hypothesis, not yet profiled:* per-line work is dominated by allocation. Each line builds a sanitized name, a label string and a key tuple. Interning series keys (look up by a borrowed key with a precomputed hash) is the next optimization to measure.
- **UDP drops silently under bursts.** The sender pushed ~340 k datagrams/s; one receive loop drained ~105 k/s, and the kernel buffer overflowed. Remedies: a larger `SO_RCVBUF` (not exposed by std or Tokio; needs `socket2`), several receive sockets with `SO_REUSEPORT`, `recvmmsg` batching on Linux, or client-side pre-aggregation (what StatsD clients do). `collector_packets` lets you compare received counts with what clients sent.

Single machine, two runs: indicative, not a capacity guarantee.

## Failure modes

| Situation | Behaviour |
|---|---|
| Malformed line, non-UTF-8 datagram | Counted in `collector_dropped{reason="parse"}`; other lines in the datagram still count |
| Cardinality bomb (user ids as tags) | Capped at `max_series`; tested with 10 series offered against a limit of 3 |
| Same name, different kind | Dropped and counted |
| Burst beyond receive capacity | Kernel drops datagrams (see above); UDP has no backpressure by design |
| Collector restart | Counters restart from 0; Prometheus `rate()` handles counter resets |
| Scrape during flush | Sees the previous complete snapshot (the `Arc<str>` swap is atomic) |

## Testing

Unit tests:
- the parser: valid lines, 11 rejection cases, tag limits;
- byte-exact exposition output with escaping and sanitization;
- histogram windows reset while totals accumulate;
- cardinality and kind-conflict accounting;
- name sanitization;
- histogram bucket bounds and edge cases.

Property test: the quantile estimate stays within 1/32 of the exact nearest-rank quantile. End-to-end
test: real UDP datagrams (including a non-UTF-8 one) → final flush on shutdown → `GET /metrics`
over HTTP with the right content type.

For production: the Prometheus client libraries, the OpenTelemetry Collector or Vector; HDR or
DDSketch histograms for mergeable, tighter-error quantiles.
