# Benchmarks: Measured Results

## Overview

Results from [`benchmarks/`](../../benchmarks/src/lib.rs) (Criterion). Every
benchmarked function is unit-tested against its alternative, so each
comparison is between implementations that produce the same result.

**Some of these results contradict common advice.** That is the point of
measuring.

## Environment and methodology

| Item | Value |
|---|---|
| Date | 2026-12-13 |
| Hardware | Apple M5, 10 logical CPUs, 24 GiB RAM, 128-byte cache lines |
| OS | macOS 26.5.2 (25F84), aarch64 |
| Compiler | rustc 1.100.1, edition 2024 |
| Profile | `bench` (inherits `release`: opt-level 3, `debug = "line-tables-only"`, thin-local LTO default, 16 codegen units) |
| Harness | criterion 0.8.2 (`default-features = false`, `cargo_bench_support`) |
| Settings | warm-up 1 s, measurement 3 s, 50 samples per benchmark |
| Isolation | **None**: a developer laptop with other applications running; no CPU pinning; power state not controlled |
| Command | `cargo bench -p benchmarks` |

Numbers are Criterion's `[lower estimate upper]` bounds of the mean.
Where two runs were made, both are shown, to illustrate run-to-run variation.
**Treat differences under ~10% as noise** in this environment. These
numbers describe this machine only; reproduce on your own hardware before
drawing conclusions.

## Static vs dynamic vs enum dispatch

`bench dispatch`: 10,000 `apply` calls.

| Variant | Time (10k calls) |
|---|---|
| Static generic (`total_static::<Percent>`; **one** concrete type) | 3.02 – 3.73 µs |
| Enum `match` (mixed `Percent`/`Fixed`) | 4.30 – 5.07 µs |
| `Box<dyn Discount>` (mixed, one heap object per rule) | 7.32 – 7.62 µs |

**Interpretation.** Static dispatch over a homogeneous slice is fastest:
the call is inlined, and the loop body is a few arithmetic instructions.
Enum dispatch handles a mixed set at the cost of a branch per element.
`dyn` adds an indirect call, which prevents inlining, plus a pointer chase
to a separate heap allocation per rule.

**Caveat.** The static variant processes a single rule type, so it is not
a strictly apples-to-apples comparison. Static dispatch *cannot* express a
heterogeneous list. The realistic choice for mixed data is enum vs `dyn`,
and here the enum was about 1.6× faster. In absolute terms, the `dyn`
overhead is under 0.5 ns per call. That matters only in hot loops.

## Clone vs borrow

`bench memory`, `distinct_words_100k`: insert 100,000 words (1,000
distinct) into a `HashSet`.

| Variant | Time |
|---|---|
| `set.insert(w.clone())` → `HashSet<String>` | 1.96 – 2.08 ms |
| `set.insert(w.as_str())` → `HashSet<&str>` | 0.88 – 0.91 ms |

**Interpretation.** Borrowing is about 2.2× faster. Each clone is a heap
allocation and a copy, even when the insert is a duplicate that gets
thrown away. This is the cost behind the "excessive cloning" anti-pattern.

## Fresh string vs reused buffer

`render_1k_rows`: format 1,000 `(u32, f64)` rows as CSV text.

| Variant | Time |
|---|---|
| New `String` each call | 82.2 – 86.0 µs |
| Reused buffer (`clear()` keeps capacity) | 88.2 – 104.9 µs |

**Interpretation: no improvement.** The cost is dominated by float
formatting (`{:.3}`), not allocation. A growing `String` reallocates only
about log₂(final size) times. The reuse "optimization" added complexity
for no measurable benefit here. It can pay off when allocation *is* the
bottleneck: many small buffers, or an allocator under contention. Measure
first.

## Array of Structures vs Structure of Arrays

`total_mass` sums an `f64` field; `id_checksum` sums a `u64` field. Each
`Particle` is 40 bytes, of which only 8 are read.

| Benchmark | n | AoS | SoA | Ratio |
|---|---:|---|---|---|
| `total_mass` (`f64`), run 1 | 10k | 5.38 – 5.72 µs | 5.38 – 6.71 µs | ≈ 1× |
| `total_mass` (`f64`), run 2 | 10k | 5.03 – 5.26 µs | 6.03 – 12.2 µs (noisy) | ≈ 1× |
| `total_mass` (`f64`), run 1 | 1M | 547 – 584 µs | 530 – 584 µs | ≈ 1× |
| `total_mass` (`f64`), run 2 | 1M | 535 – 574 µs | 507 – 523 µs | ≈ 1.07× |
| `id_checksum` (`u64`) | 10k | 3.03 – 3.36 µs | 0.62 – 0.67 µs | **≈ 5×** |
| `id_checksum` (`u64`) | 1M | 554 – 662 µs | 74 – 88 µs | **≈ 7.6×** |

**Why the float sum shows no difference.** I checked the release assembly
(`cargo rustc --release -p benchmarks --lib -- --emit=asm -C codegen-units=1`):

| Function | Emitted |
|---|---|
| `total_mass_aos` | scalar `fadd d` only |
| `total_mass_soa` | scalar `fadd d` (it loads 128-bit vectors with `ldp q`, but still adds one lane at a time) |
| `id_checksum_soa` | vector `add.2d` |
| `id_checksum_aos` | scalar `add` |

Floating-point addition is not associative, so the compiler must keep the
sum's exact left-to-right order and cannot vectorize or split it into
parallel accumulators. Both layouts are therefore limited by the latency
of a dependent chain of `fadd` instructions, not by memory. At about 1.8
billion adds per second, that latency, not bandwidth, is the bottleneck.

Integer addition (with `wrapping_add`) *is* associative, so LLVM
vectorizes the SoA loop: contiguous `u64`s go into SIMD lanes. In AoS the
`id` fields are 40 bytes apart, so the same loop stays scalar.

**Lessons.**

1. Data layout matters only when memory or vectorization is the
   bottleneck. Find the bottleneck before changing the layout.
2. To speed up float reductions, use multiple accumulators (which changes
   the rounding), integer or fixed-point math, or explicit SIMD. Each
   changes results or complexity; document the trade-off.

## Sequential vs Rayon

`bench parallel`, `sum_of_squares`: one wrapping multiply-add per element.

| n | Sequential | Rayon | Rayon vs sequential |
|---:|---|---|---|
| 1,000 | 105 – 111 ns | 28.1 – 29.9 µs | **≈ 270× slower** |
| 100,000 | 10.9 – 12.0 µs | 56.5 – 62.4 µs | **≈ 5× slower** |
| 10,000,000 | 1.19 – 1.22 ms | 0.70 – 0.76 ms | ≈ 1.7× faster |

**Interpretation.**

- The sequential loop is vectorized and runs at about 8–9 billion
  elements per second; there is little left to parallelize.
- Rayon's fixed cost (waking pool threads, splitting work, stealing,
  joining) is on the order of tens of microseconds here. Below roughly
  100k cheap elements, it dominates.
- At 10M elements (80 MB of `u64`), the work is memory-bandwidth bound,
  so 10 cores give 1.7×, not 10×.
- Parallelism pays off when **per-element work is expensive** (parsing,
  hashing, compression) or data sets are large. For cheap loops, check
  the input size first: `if n < THRESHOLD { seq } else { par }`, or tune
  Rayon's `with_min_len`.

## False sharing

`bench false_sharing`: two scoped threads, each performing 1,000,000
`fetch_add(1, Relaxed)` on **its own** `AtomicU64`. Time includes spawning
and joining the two threads. Run twice on the same machine (the
`sysctl hw.cachelinesize` reports 128 bytes); Criterion settings for this
file: warm-up 1 s, measurement 5 s, 30 samples.

| Layout | Run 1 | Run 2 |
|---|---|---|
| Counters adjacent (16-byte struct, same cache line) | 9.68 – 10.01 ms | 9.31 – 9.88 ms |
| Each counter `#[repr(align(64))]` | 1.86 – 2.24 ms | 1.69 – 1.75 ms |
| Each counter `#[repr(align(128))]` | 1.69 – 1.74 ms | 1.68 – 2.75 ms |

(A first exploratory run without the 64-byte variant gave 7.95 – 9.09 ms
vs 1.88 – 2.15 ms.)

**Interpretation.** Sharing a cache line made the *independent* counters
about 5× slower: each increment needs exclusive ownership of the line, so
the line bounces between the two cores. Padding removes the contention.

**Unexpected result.** Although the OS reports 128-byte cache lines, 64-byte
spacing performed as well as 128-byte spacing in this experiment. I have not
investigated why, and won't guess. The practical advice is unchanged: 128-byte
padding (what `crossbeam_utils::CachePadded` uses on aarch64 macOS and
x86_64) is the safe default for hot per-thread data, at the cost of more
memory.

## Reproducing

```bash
cargo bench -p benchmarks                       # all (about 2–3 minutes)
cargo bench -p benchmarks --bench parallel      # one file
cargo bench -p benchmarks -- "id_checksum"      # filter by name
```

Criterion stores baselines in `target/criterion/`. Pass
`--save-baseline before` and `--baseline before` to compare changes. HTML
reports need the `html_reports` feature, which is disabled here to keep
dependencies small.

## Official References

- Criterion.rs user guide: <https://bheisler.github.io/criterion.rs/book/>
- `std::hint::black_box`: <https://doc.rust-lang.org/std/hint/fn.black_box.html>
- Rayon FAQ / `with_min_len`: <https://docs.rs/rayon/latest/rayon/iter/trait.IndexedParallelIterator.html#method.with_min_len>
- The Rust Performance Book: <https://nnethercote.github.io/perf-book/>
