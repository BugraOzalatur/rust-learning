# The Standard Library: A Working Guide

## Overview

`std` is small compared with Python's or Java's standard libraries. It has no HTTP, no JSON, no
regex, no random numbers. But what it has is carefully designed and stable. This guide covers the
modules used in nearly every program, with the decisions that matter. All code is from
`examples/std-library` (and its tests).

| Module | What's there | Common external complements |
|---|---|---|
| `collections` | `Vec`, `VecDeque`, `HashMap`, `BTreeMap`, `HashSet`, `BTreeSet`, `BinaryHeap` | `indexmap` (insertion order), `smallvec` |
| `string`, `str`, `char`, `fmt` | UTF-8 strings, formatting | `regex`, `unicode-segmentation` |
| `convert`, `borrow` | `From`, `TryFrom`, `AsRef`, `Cow` | |
| `io`, `fs`, `path`, `env`, `process` | Streams, files, paths, environment, subprocesses | `tempfile`, `walkdir` |
| `sync`, `thread`, `time` | Locks, atomics, channels, one-time init, threads, clocks | `parking_lot`, `crossbeam`, `rayon` |
| `net` | Blocking TCP/UDP | `tokio` for async |
| `error` | The `Error` trait | `thiserror`, `anyhow` |

`core` is the subset without allocation or an OS (usable in `no_std`); `alloc` adds heap types. `std`
re-exports both.

## Collections

The decision table is in [Engineering decision guides](../36-reference/decision-guides.md#collections).
The short version: `Vec` unless you have a reason. Below are the idioms that make the other
collections pay off.

**Entry API:** insert-or-update with a single lookup:

```rust,ignore
{{#include ../../examples/std-library/src/collections.rs:entry}}
```

**Ordered maps answer range queries:**

```rust,ignore
{{#include ../../examples/std-library/src/collections.rs:range}}
```

**Top-k with a bounded heap:** O(n log k) time, O(k) memory:

```rust,ignore
{{#include ../../examples/std-library/src/collections.rs:heap}}
```

**`VecDeque` as a ring buffer:**

```rust,ignore
{{#include ../../examples/std-library/src/collections.rs:deque}}
```

**`HashSet::insert` returns whether the value was new:**

```rust,ignore
{{#include ../../examples/std-library/src/collections.rs:dedup}}
```

Facts worth knowing (*guarantees* from the std docs unless noted):
- `HashMap` iteration order is unspecified and differs between runs (random hashing keys). Sort or
  use `BTreeMap` when output must be deterministic.
- The default hasher (SipHash 1-3) resists HashDoS. It's slower than non-cryptographic hashers.
  Switch only for trusted keys, after measuring.
- `Vec::with_capacity` avoids repeated reallocation when the size is known. Growth is amortized
  O(1) anyway; the exact growth factor is an *implementation detail*.
- `sort` is stable; `sort_unstable` is usually faster and doesn't allocate.

## Strings: which type?

| Situation | Type |
|---|---|
| Function parameter that only reads | `&str` (accepts `&String` through deref) |
| Owned, growable text in a struct or return value | `String` |
| Sometimes borrowed, sometimes modified | `Cow<'_, str>` |
| Shared immutable text, cloned often | `Arc<str>` (one allocation, cheap clones) |
| File paths | `Path` / `PathBuf`: may not be valid UTF-8 |
| OS strings (env vars, arguments) | `OsStr` / `OsString` |
| Bytes that may not be UTF-8 | `&[u8]` / `Vec<u8>`; `String::from_utf8_lossy` to display |
| Interop with C | `CStr` / `CString` (NUL-terminated) |

Strings are UTF-8, so indexing by integer isn't allowed (a character can be 1–4 bytes). Slicing
`&s[a..b]` panics if a boundary falls inside a character. Iterate with `chars()` (Unicode scalar
values) or `bytes()`. User-perceived characters (grapheme clusters, like emoji with modifiers) need
the `unicode-segmentation` crate. See [Strings](README.md#strings) for the basics.

## Conversions

`TryFrom` for fallible conversions, `FromStr` for parsing, `From` for infallible ones. Never `as`
for narrowing (it truncates silently):

```rust,ignore
{{#include ../../examples/std-library/src/convert.rs:try_from}}
```

`AsRef` makes functions accept every reasonable argument type:

```rust,ignore
{{#include ../../examples/std-library/src/convert.rs:as_ref}}
```

`Cow` avoids allocating in the common case:

```rust,ignore
{{#include ../../examples/std-library/src/convert.rs:cow}}
```

Implement `From<A> for B`, never `Into` directly: `Into` comes for free through a blanket
implementation, and `?` uses `From` to convert error types.

## I/O, files and paths

Write against `impl Read`/`impl Write`, not `File`: the same function then works with files,
sockets, stdin, and byte slices in tests:

```rust,ignore
{{#include ../../examples/std-library/src/io.rs:generic_io}}
```

Buffer small writes, and flush explicitly so errors aren't lost in `drop`:

```rust,ignore
{{#include ../../examples/std-library/src/io.rs:bufwriter}}
```

Replace files atomically: write to a temporary file, sync it, rename it. This is the same technique
as dataproc's output and kvdb's compaction:

```rust,ignore
{{#include ../../examples/std-library/src/io.rs:atomic_write}}
```

Match on `ErrorKind` to treat specific errors differently:

```rust,ignore
{{#include ../../examples/std-library/src/io.rs:error_kind}}
```

More: `fs::read_to_string`/`fs::write` for small whole files; `BufRead::lines()` allocates a
`String` per line (reuse a buffer with `read_line` in hot loops); `Path::join`, `extension`,
`file_stem` instead of string manipulation; `std::process::Command` with separate `.arg()` calls
(no shell, no injection). For durability, the containing directory also needs an fsync after a
rename on Linux (dataproc does this; the example above keeps it short).

## Synchronization, threads and time

One-time initialization without macros or crates (`LazyLock` since 1.80, `OnceLock` since 1.70):

```rust,ignore
{{#include ../../examples/std-library/src/sync.rs:lazy}}
```

Pick the primitive by access pattern: an atomic for a counter, an `RwLock` for read-mostly data, a
`Mutex` for the rest. Lock poisoning (a thread panicked while holding the lock) is recovered here
with `into_inner`. That's acceptable when the data stays consistent at every step:

```rust,ignore
{{#include ../../examples/std-library/src/sync.rs:shared}}
```

Bounded channels give backpressure; scoped threads can borrow from the enclosing function:

```rust,ignore
{{#include ../../examples/std-library/src/sync.rs:channel}}
```

Two clocks with different purposes:

```rust,ignore
{{#include ../../examples/std-library/src/sync.rs:time}}
```

Deeper coverage: [Concurrency](../08-concurrency/README.md) (atomics, memory ordering, Loom) and
[Async](../09-async-programming/README.md).

## Common mistakes

| Mistake | Fix |
|---|---|
| `contains_key` then `insert` (two lookups) | `entry()` |
| Relying on `HashMap` order in output or tests | Sort, or `BTreeMap` |
| `s[0..1]` on user text | `chars().next()`; panics on multi-byte characters otherwise |
| `x as u16` on a value that may not fit | `u16::try_from(x)?` |
| Unbuffered `writeln!` in a loop to a file or socket | `BufWriter`, then `flush()` |
| `File::create(target)` to "update" a file | Temporary file + `sync_all` + `rename` |
| `SystemTime` for measuring durations | `Instant` |
| Forgetting to drop the original `Sender` | The receiver never finishes; `drop(tx)` after cloning |
| `lazy_static!`/`once_cell` in new code | `LazyLock`/`OnceLock` |

## Official references

- Standard library docs: <https://doc.rust-lang.org/std/>
- `std::collections` module docs (performance table): <https://doc.rust-lang.org/std/collections/>
- The Rust Book, chapter 8 (common collections): <https://doc.rust-lang.org/book/ch08-00-common-collections.html>
