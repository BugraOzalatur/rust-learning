# Heap Allocations, Counted

## Overview

"Avoid unnecessary allocations" is common advice. This page *counts* them.
[`experiments/allocation-analysis`](../../experiments/allocation-analysis/src/main.rs)
installs the counting global allocator from the
[unsafe chapter](../11-unsafe-rust/README.md#example-4-a-counting-global-allocator)
and measures common idioms exactly, with no sampling.

```bash
cargo run -p allocation-analysis --release
```

## Results

Environment: rustc 1.100.1, aarch64-apple-darwin, 2026-12-13. The output
was byte-for-byte identical in debug and release builds. `words` is 1,000
short `String`s with 100 distinct values. "bytes" is the total requested,
including growth from `realloc`.

| Scenario | allocs | reallocs | bytes |
|---|---:|---:|---:|
| iterator `map` + `filter` + `sum` over 1000 ints | 0 | 0 | 0 |
| `Vec::new` + 1000 `push` (`u32`) | 1 | 8 | 4096 |
| `Vec::with_capacity(1000)` + 1000 `push` | 1 | 0 | 4000 |
| `(0..1000).collect::<Vec<_>>()` (exact size hint) | 1 | 0 | 4000 |
| `filter(..).collect()` (unknown final size) | 1 | 7 | 2048 |
| `words.clone()` → `Vec<String>` | **1001** | 0 | 26900 |
| `words.iter().map(String::as_str).collect::<Vec<&str>>()` | 1 | 0 | 16000 |
| `String +=` in a loop (1000 pieces) | 1 | 9 | 4096 |
| `words.concat()` | 1 | 0 | 2900 |
| `format!("{a}-{b}")` once | 1 | 0 | 8 |
| `write!` 1000 times into one reused `String` | 1 | 0 | 8192 |
| `HashMap<&str, usize>` word count (100 distinct keys) | 6 | 0 | 6348 |
| `HashMap<String, usize>` with `entry(w.clone())` | **1006** | 0 | 11264 |
| 1000 × `Box<dyn Fn>` capturing a `u32` | **1001** | 0 | 20000 |
| 1000 × `Box<dyn Fn>` non-capturing closure | 1 | 0 | 16000 |
| `String::new()` + `Vec::<u8>::new()` | 0 | 0 | 0 |

## What the numbers show

- **Iterators allocate nothing.** Only `collect` (into a heap collection) does.
- **Size hints matter.** `(0..1000).collect()` knows its length and allocates once. After `filter`, the final size is unknown, so the `Vec` grows by doubling: 7–8 reallocations. That is *amortized* O(1) per push, not free. Use `with_capacity` when you know the size.
- **Cloning a `Vec<String>` is N+1 allocations**: one for the outer buffer and one per string. Borrowing (`Vec<&str>`) is one.
- **`entry(w.clone())` clones on every call, even for keys that already exist.** 1000 lookups gave 1006 allocations, although only 100 keys are stored; the other 900 clones were made and immediately freed. Fixes: use `HashMap<&str, _>` when the keys outlive the map. Otherwise look up first with `get_mut(w.as_str())` and only call `insert(w.to_owned(), ..)` on a miss. (This is the allocation-count view of the [clone vs borrow benchmark](../10-performance/benchmarks.md#clone-vs-borrow).)
- **`Box<dyn Trait>` allocates once per object, unless the object is zero-sized.** A closure that captures nothing is a ZST, and boxing a ZST never allocates. The single remaining allocation is the outer `Vec`'s buffer of fat pointers (1000 × 16 bytes).
- **Empty collections don't allocate.** `String::new()` and `Vec::new()` are free, which is why they are `const fn`.
- **`concat` and `join` pre-compute the length:** one allocation, versus 1 + 9 reallocations for `+=` in a loop.

All growth counts above are *implementation details* of the current std
(the doubling strategy and the minimum non-zero capacity). The integration
test `examples/unsafe-rust/tests/alloc_count.rs` therefore asserts only
the stable facts: 0 for pure iterator code, exactly 1 for a pre-sized
buffer, and at least one reallocation when growing from empty.

## How to measure allocations in your own code

| Tool | What it gives | Platform |
|---|---|---|
| A counting `#[global_allocator]` (this page) | Exact counts in tests; can be asserted in CI | All |
| `dhat` crate (`dhat::Alloc` + `dhat::Profiler`) | Allocation sites, lifetimes, peak heap usage | All |
| `heaptrack` | Allocation flame graphs, no code changes | Linux |
| Instruments ("Allocations" template) | Allocation timeline and call stacks | macOS |
| `valgrind --tool=massif` / `dhat` | Heap snapshots over time | Linux |

**Cheaper allocation rather than fewer:** an alternative global allocator
(`mimalloc`, `jemallocator` via `tikv-jemallocator`) can help allocation-heavy
multi-threaded services. It is a one-line change, but measure it on your
own workload. An arena (`bumpalo`) helps when many objects share one
lifetime.

## Official References

- `std::alloc::GlobalAlloc`: <https://doc.rust-lang.org/std/alloc/trait.GlobalAlloc.html>
- `Vec` capacity and reallocation: <https://doc.rust-lang.org/std/vec/struct.Vec.html#capacity-and-reallocation>
- The Rust Performance Book, "Heap Allocations": <https://nnethercote.github.io/perf-book/heap-allocations.html>
- dhat crate: <https://docs.rs/dhat>
