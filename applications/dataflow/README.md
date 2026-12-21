# dataflow (advanced): parallel staged pipeline

A library for running a stream of items through stages, each on N threads. It uses std only
(threads, `sync_channel`, `Mutex`, atomics). Output keeps input order, memory is bounded,
backpressure works end to end, and the first error stops everything.

```rust,ignore
let (summary, report) = Pipeline::source(records, 256)        // iterator of Result<T, E>
    .map("parse", 4, parse)                                   // Fn(T) -> Result<U, E>, 4 threads
    .filter_map("valid", 2, |r| Ok(r.is_valid().then_some(r)))
    .fold(Summary::default(), Summary::add)?;                 // runs on the calling thread
println!("{report}");                                         // per-stage items, busy, blocked
```

## Architecture

```text
source ─▶ [chan cap] ─▶ dispatcher ─▶ [work chan] ─▶ worker × N ─▶ [results] ─▶ reorder ─▶ [chan cap] ─▶ …
                            ▲                                                      │
                            └────────────── window tokens (bounded) ◀──────────────┘
```

| Mechanism | Purpose |
|---|---|
| Sequence numbers + `BTreeMap` reorder buffer | Output in input order, though workers finish out of order |
| Token window (`max(capacity, 2·workers)`) | The dispatcher needs a token per item; the reorder thread returns it on emit. **Bounds the reorder buffer** even when one item is slow |
| `sync_channel` everywhere | Backpressure: a slow sink blocks producers all the way back to the source (tested) |
| `catch_unwind` per item | A panicking stage function becomes `PipelineError::Panicked { stage }` instead of a lost item and a deadlock |
| Joining every thread in `fold` | A panic *outside* a stage (e.g. in the source iterator) is reported, not mistaken for end of input (tested) |
| Dropping the receiver | Shutdown cascades: each thread exits when its send or receive fails |

**Memory:** at most `cap + window + cap` items per stage, plus one per thread. Independent of input size.
**Ordering guarantee:** items, and the *first error in input order*, arrive in input order (tested: a slow error at item 3 wins over a fast one at item 7).

## Measurements

`cargo run --release -p dataflow --example compare`: Apple M5 (10 hardware threads), rustc 1.100.1,
best of 3 per method, two consecutive runs. The workload is a 64-bit mixing function, `rounds`
iterations per item; all methods produce the same checksum (asserted).

| Workload | sequential | rayon | dataflow (per item) | dataflow (batches of 4096) |
|---|---|---|---|---|
| 20 000 items × 20 000 rounds (heavy) | 610–643 ms | 83–87 ms (7.4×) | 106–112 ms (5.7×) | 144 ms (4.2–4.5×) |
| 2 000 000 items × 10 rounds (tiny) | 6.0–6.1 ms | 1.2 ms (5.0–5.1×) | **4.35–4.40 s (~0.001×)** | 1.9–2.1 ms (2.9–3.1×) |

What this shows:

- **Per-item overhead is about 2.2 µs** (4.4 s / 2 M). Each item crosses four channels and a mutex. Tiny items are about 700× slower than a plain loop. **Batch them.**
- **Batches must outnumber workers.** In the heavy workload, 20 000 / 4096 gives only 5 batches for 10 workers, so half the cores idle, and batching made it *slower* (4.3× vs 5.7×).
- **Rayon wins on in-memory data parallelism** (work stealing, no ordering, no channels). This design is for what Rayon doesn't do: *streaming* input that doesn't fit in memory, ordered output, bounded memory, per-stage threads (for example blocking I/O in one stage), and per-stage metrics.

Single machine, two runs: indicative only. Re-measure on your hardware.

## Failure modes

| Failure | Behaviour |
|---|---|
| Stage returns `Err` | Delivered in input order; pipeline cancelled; an infinite source stops within ~100 items (tested) |
| Stage panics | `Panicked { stage }`, no deadlock (tested) |
| Source iterator panics | `Panicked { stage: "source" }` from the join check (tested) |
| `Err` item from the source | `Stage { stage: "source", .. }` (tested) |
| Sink is slow | Producers block; items ahead of the sink stay within the computed bound (tested) |
| A stage function blocks forever | The pipeline hangs. There are no per-item timeouts; put timeouts inside I/O stages |
| Panic with `panic = "abort"` | The process aborts; `catch_unwind` needs unwinding |

## Testing

Ordering under random latency; fail-fast with an infinite source; error ordering; worker panic;
source panic; source error item; a backpressure bound; a property test against the equivalent
sequential `map`/`filter` for random data, worker counts and capacities (32 cases); a doctest.
Tests use real (short) thread sleeps to create uneven timing. They assert order and bounds,
never durations.

Alternatives: `rayon` (in-memory data parallelism), `crossbeam-channel` (faster MPMC channels;
would remove the work-queue mutex), Tokio streams with `buffered(n)` for async I/O stages.
