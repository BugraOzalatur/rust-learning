# Debugging Rust Programs

## Overview

Safe Rust removes memory-corruption heisenbugs, so most debugging is about logic, concurrency,
performance and integration. This chapter lists the tools in order of how often they pay off, and
ends with real debugging sessions from building this repository.

## Read the compiler first

Most Rust "debugging" happens before the program runs. Read the *whole* diagnostic: the notes and
help lines usually contain the fix. `rustc --explain E0XXX` gives the long explanation. When
generics or macros make errors opaque:

- add type annotations to pin down what the compiler inferred (`let x: Vec<u8> = …`);
- `cargo expand` (a separate tool) shows code after macro expansion;
- reduce the problem to a minimal snippet; it often explains itself.

Common errors and fixes: [Troubleshooting](../35-troubleshooting/README.md).

## Print debugging done well

- `dbg!(expr)` prints file, line, the expression and its `Debug` value to stderr, and returns the
  value, so it can wrap sub-expressions. The workspace lint `clippy::dbg_macro` makes sure none are
  committed.
- `#[derive(Debug)]` on every type (with secrets wrapped in `Redacted`, [Security](../19-security/README.md)).
  `{:#?}` pretty-prints nested structures.
- In services, use `tracing` events with fields and `RUST_LOG=my_crate=debug` instead of
  `println!`: they carry span context (request ids) and can stay in the code at `debug` level.

## Panics and backtraces

```text
RUST_BACKTRACE=1 cargo run      # backtrace on panic
RUST_BACKTRACE=full cargo run   # including frames from std internals
```

Release builds need debug info for useful backtraces. This workspace sets
`debug = "line-tables-only"` in the release profile for file:line in backtraces and profiles at a
modest size cost ([Build and deployment](../31-devops/README.md)). `std::panic::set_hook` can log
panics through `tracing` in services.

## Debuggers

`rust-lldb` and `rust-gdb` (installed with the toolchain) wrap LLDB/GDB with pretty-printers for
`Vec`, `String`, `Option`, `HashMap` and other std types. IDEs (VS Code with CodeLLDB, RustRover)
use the same debuggers. Practical notes:

- Debug builds (`cargo build`) are easiest to step through; optimized builds reorder and inline code.
- Set breakpoints on `rust_panic` to stop at any panic before unwinding.
- Async code is harder to step through: the call stack shows the executor polling a state
  machine. Logs with span context and `tokio-console` (task-level view of a running Tokio
  application, needs the `tokio_unstable` cfg) are often more productive.

## Concurrency bugs

| Bug | Tool |
|---|---|
| Wrong memory ordering in atomics | Loom model checking ([Testing](../17-testing/README.md#model-checking-concurrency-with-loom)) |
| Data races in `unsafe` code | Miri; ThreadSanitizer (nightly `-Zsanitizer=thread`) |
| Deadlocks | A debugger's thread backtraces (`thread apply all bt` in GDB, `bt all` in LLDB); consistent lock ordering |
| Stalled async tasks | `tokio-console`; check for blocking calls in async code |
| Lost wakeups, ordering bugs | Logs with timestamps and ids; reproduce with many repeated test runs |

## Memory and undefined behaviour

- **Miri** (`cargo +nightly miri test`) for UB in unsafe code: aliasing violations, use after
  free, out-of-bounds, invalid values ([Unsafe Rust](../11-unsafe-rust/README.md)).
- **Sanitizers** (nightly): `RUSTFLAGS="-Zsanitizer=address"` for memory errors across FFI, where
  Miri can't follow.
- **Leaks and growth:** heap profilers (`heaptrack` on Linux; Instruments on macOS; the `dhat`
  crate for in-process heap profiling). Most "leaks" in Rust are unbounded collections, not
  forgotten frees.

## Performance problems

Measure, then profile; never guess. Covered in [Performance](../10-performance/README.md):
Criterion for micro-benchmarks, sampling profilers (`perf`, `samply`, macOS `sample`/Instruments,
`cargo flamegraph`) for whole programs.

## Real sessions from this repository

These are the debugging stories behind fixes recorded in VERIFICATION.md and the application
TESTING.md files.

**1. job-queue: every heartbeat reported "lease lost".** After introducing per-claim lease tokens
(fencing), workers cancelled their own jobs. The tests showed the symptom but not the cause. A
temporary `debug!` log of the tokens sent and renewed showed that the heartbeat sent **job ids**
while the database compared **lease ids**: the worker's running map was still keyed by job id.
Fix: key the map by lease id. The temporary log was removed afterwards. *Lesson:* when two
identifiers have the same type (`Uuid`), a newtype per identifier would have turned this into a
compile error.

**2. dataproc: CSV didn't scale with workers.** Benchmarks showed the same time with 1 and 8
workers, and the engine's own statistics showed the reader busy for the whole run. A sampling
profile (`/usr/bin/sample <pid> 1`) of the reader thread showed allocator calls next to CSV
tokenizing: each record grew from an empty buffer. Pre-sizing it from the previous record gave
2.7–3×. *Lesson:* build stage timings into pipelines; they told us *where* to profile.

**3. rest-api: oversized bodies returned 400 instead of 413.** A test of the body limit failed.
Reading axum's rejection type showed that the length limit surfaces as a JSON rejection, and the
code mapped every JSON rejection to 400. *Lesson:* error mapping code needs tests for each
mapped case, not only the common one.

**4. Seeded bugs that pass native tests.** In a scratch crate, three intentional UB bugs
(overlapping `&mut`, use after free, an out-of-bounds read) ran "fine" natively, with plausible
output. Miri reported each one with the exact violation. *Lesson:* for unsafe code, passing tests
prove little; run Miri.

## Checklist

- [ ] Read the full compiler diagnostic and `rustc --explain`
- [ ] Reproduce with a test before fixing; keep it as a regression test
- [ ] `RUST_BACKTRACE=1` for panics; line tables in release builds
- [ ] Structured logs with ids instead of ad-hoc prints in services
- [ ] Loom for atomics, Miri for unsafe, sanitizers across FFI
- [ ] Profile before optimizing; build stage timings into pipelines
