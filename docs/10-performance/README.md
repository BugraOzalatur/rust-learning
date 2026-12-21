# Performance Engineering

## Overview

Rust gives you control over performance. It does not give you performance
automatically. The workflow is always the same:

```mermaid
flowchart LR
    A["Define the goal<br/>(latency p99, throughput, memory, binary size)"] --> B["Measure a realistic workload<br/>(release build!)"]
    B --> C["Profile: where is the time going?"]
    C --> D["Form a hypothesis"]
    D --> E["Change one thing"]
    E --> F["Measure again;<br/>keep only real improvements"]
    F --> C
```

Pages in this part:

- [Benchmarks: measured results](benchmarks.md): dispatch, clones, buffer reuse, AoS/SoA with assembly, Rayon thresholds, false sharing.
- [Heap allocations, counted](../04-memory-management/allocations.md): exact allocation counts for common idioms.
- [Compilation pipeline](../02-language-internals/compilation-pipeline.md): what the optimizer does, with an assembly experiment.

## First checks (they solve most "Rust is slow" reports)

1. **Are you running a release build?** `cargo run --release` / `cargo bench`. Debug builds are often 10–100× slower for iterator-heavy code. That figure is typical, not guaranteed; measure your own code.
2. **Are you measuring the right thing?** Use `std::hint::black_box` on inputs and outputs, warm up, and use enough samples (Criterion does all three).
3. **Is I/O unbuffered?** Wrap readers and writers in `BufReader`/`BufWriter`. Lock `stdout` once in loops (`let mut out = io::stdout().lock();`).
4. **Is the algorithm right?** No micro-optimization beats going from O(n²) to O(n log n).
5. **Are you allocating in a loop?** Count allocations first ([allocations](../04-memory-management/allocations.md)).

## Profiling

| Tool | Platform | What it gives | Command |
|---|---|---|---|
| **samply** | macOS, Linux, Windows | Sampling profiler; opens the Firefox Profiler UI | `cargo install samply` → `samply record ./target/release/app` |
| **cargo-flamegraph** | Linux (perf), macOS (dtrace) | Flame graph SVG | `cargo install flamegraph` → `cargo flamegraph --bin app` |
| **perf** | Linux | Hardware counters (cache misses, branch misses, IPC) | `perf stat -e cache-misses ./app`, `perf record -g` |
| **Instruments** | macOS | Time Profiler, Allocations, System Trace | Xcode → Instruments |
| **VTune** / **AMD uProf** | x86 | Microarchitecture analysis | Vendor tools |
| **tokio-console** | Async (Tokio) | Task poll times, wakers, blocked tasks | Needs the `tokio_unstable` cfg and `console-subscriber` |
| **cargo-show-asm** | All | Assembly of one function | `cargo asm --release crate::path::fn` |
| **cargo build --timings** | All | Compile-time profile (HTML) | Built into Cargo |

For readable profiles of release builds, keep **debug line tables**. This
repository's `[profile.release]` sets `debug = "line-tables-only"`, which
gives file and line information without full debug info. On Linux, also
consider `-C force-frame-pointers=yes` for cheaper and more reliable stack
unwinding.

*Not run in this repository:* none of the profilers above were run as part
of the measurements. The assembly inspection in
[benchmarks](benchmarks.md#array-of-structures-vs-structure-of-arrays) used
`rustc --emit=asm` directly.

## Build profiles: measured binary size

`applications/todo-cli` (clap, serde, serde_json, thiserror), built on
2026-12-13 with rustc 1.100.1 for aarch64-apple-darwin. Sizes are from
`stat`:

| Configuration | Size (bytes) | vs `release` |
|---|---:|---:|
| `release` (opt-level 3, line tables, 16 codegen units, thin-local LTO) | 1,276,136 | 100% |
| `release` + `strip` (after the fact) | 902,736 | 71% |
| `release` + `lto = "fat"` + `codegen-units = 1` | 888,168 | 70% |
| `release` + `panic = "abort"` + `strip = "symbols"` | 769,984 | 60% |
| `opt-level = "s"` + fat LTO + cgu 1 + abort + strip | 518,496 | 41% |
| **`release-small`**: `opt-level = "z"` + fat LTO + cgu 1 + abort + strip | **469,760** | **37%** |

Both the `release` and `release-small` binaries were run (`--help`) after
building. Trade-offs of each setting:

| Setting | Effect | Cost |
|---|---|---|
| `lto = "fat"`, `codegen-units = 1` | Cross-crate inlining and dead-code removal; often faster and smaller | Much longer release builds; little parallelism |
| `opt-level = "s"` / `"z"` | Smaller code | Usually slower; measure before using on hot services |
| `panic = "abort"` | No unwinding tables or landing pads | `catch_unwind` stops working (worker pools, FFI trampolines and test harnesses that rely on it break); no destructors run on panic |
| `strip = "symbols"` | Removes the symbol table | Backtraces and profiles lose function names; keep the unstripped binary or a separate debug-info file for crash analysis |
| `debug = "line-tables-only"` | Profiles and backtraces have file and line | Larger unstripped binary |

Other size levers, not measured here: disable default features of
dependencies (as done for criterion, tokio and syn in this workspace);
avoid `format!` and `Debug` in `no_std` targets; check what takes space
with `cargo bloat --release --crates`.

## Profile-guided optimization (PGO)

PGO builds an instrumented binary, runs it on a representative workload,
and recompiles using the recorded branch and call frequencies. The Rust
compiler itself is built with PGO.

```bash
rustup component add llvm-tools-preview
cargo install cargo-pgo
cargo pgo build                 # instrumented binary
./target/<triple>/release/app <representative workload>
cargo pgo optimize              # rebuild with the profile
```

*Not measured here.* Gains depend heavily on the workload (branchy code
such as parsers, interpreters and compilers benefits most). An
unrepresentative training run can make things slower. BOLT (`cargo pgo bolt`)
is a further post-link optimization step, on Linux only.

## CPU features and SIMD

| Approach | Stability | Notes |
|---|---|---|
| **Auto-vectorization** | Stable | LLVM vectorizes simple loops. Verify in the assembly: the [AoS/SoA experiment](benchmarks.md#array-of-structures-vs-structure-of-arrays) showed integer sums vectorized (`add.2d`) while float sums did not, because FP addition is not associative |
| Write code the vectorizer likes | Stable | Contiguous slices, `chunks_exact`, no early exits, no bounds checks inside the loop (iterate, or slice once before the loop), integer or "fast" reductions done by hand with several accumulators |
| `-C target-cpu=native` | Stable | Enables every instruction set of the *build* machine. The binary may crash with `SIGILL` on older CPUs. Use only for binaries that run where they are built |
| `#[target_feature(enable = "avx2")]` + runtime detection (`is_x86_feature_detected!`) | Stable | Multiversioning: pick the fastest implementation at runtime. Calling such a function is `unsafe` unless the caller has the same features |
| `std::arch` intrinsics | Stable | Platform-specific; `unsafe`; maximum control |
| `std::simd` (portable SIMD) | **Nightly only** | Portable vector types; not for this stable workspace |
| Crates: `wide`, `pulp`, `simdeez` | Stable | Portable abstractions; check maintenance first ([crate guide](../../resources/crate-selection-guide.md)) |

## Concurrency and the memory hierarchy

- **False sharing** (measured in [benchmarks](benchmarks.md#false-sharing)): two threads each incrementing their *own* atomic counter were about 5× slower when the counters shared a cache line. Pad hot per-thread data (`#[repr(align(128))]`, or `crossbeam_utils::CachePadded`).
- **Parallelism has a fixed cost:** Rayon was about 270× *slower* than a sequential loop on 1,000 cheap elements ([results](benchmarks.md#sequential-vs-rayon)).
- **Memory bandwidth is shared:** a memory-bound loop gained only 1.7× from 10 cores.
- **Contended locks serialize work.** Shard state (one lock per shard), use per-thread accumulators merged at the end, or use message passing (see [concurrency](../08-concurrency/README.md)).

## Compile time

Slow builds hurt engineering velocity, and that is a performance problem too.

| Lever | Effect |
|---|---|
| `cargo check` in the edit loop; `cargo clippy` before committing | No code generation |
| Split large crates into a workspace | Parallel and incremental compilation across crates |
| Disable unused dependency features | Fewer crates and less code (`cargo tree -e features`) |
| Fewer large generic functions; use the non-generic inner-function trick ([traits chapter](../07-generics-traits/README.md#choosing-generic-signatures)) | Less monomorphized code |
| Avoid heavy proc macros on hot paths | `syn` with minimal features (see [macros](../12-macros/README.md)) |
| A faster linker (`lld`, or `mold` on Linux) | Faster incremental relinking. Recent Rust uses `lld` by default on x86_64 Linux |
| `cargo build --timings` | Shows which crates dominate the build |

## Common Mistakes

| Mistake | Fix |
|---|---|
| Benchmarking a debug build | `--release`, `cargo bench` |
| Optimizing without a profile | Profile first; the hot spot is rarely where you guessed |
| "Use SoA, it's faster" / "reuse buffers" / "parallelize it" as rules | Each was *false* for at least one realistic case in [benchmarks](benchmarks.md). Measure |
| Reporting one number without its environment | Record hardware, OS, rustc version, profile, method and variance (AGENTS.md rule 4) |
| `target-cpu=native` in distributed binaries | A conservative baseline plus runtime feature detection |
| Ignoring tail latency | Measure p99/p999 under load, not just the mean |

## Official References

- The Rust Performance Book: <https://nnethercote.github.io/perf-book/>
- Cargo profiles: <https://doc.rust-lang.org/cargo/reference/profiles.html>
- rustc codegen options (`lto`, `codegen-units`, `target-cpu`): <https://doc.rust-lang.org/rustc/codegen-options/index.html>
- rustc book, profile-guided optimization: <https://doc.rust-lang.org/rustc/profile-guided-optimization.html>
- `std::arch`: <https://doc.rust-lang.org/std/arch/index.html>
- samply: <https://github.com/mstange/samply>
- cargo-pgo: <https://github.com/Kobzol/cargo-pgo>
- min-sized-rust: <https://github.com/johnthagen/min-sized-rust>
