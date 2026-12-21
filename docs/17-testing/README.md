# Testing Rust Code

## Overview

Rust's compiler removes whole classes of bugs (data races, use after free, null dereferences),
but it does nothing for logic errors, protocol mistakes, lost wakeups, wrong error handling or
performance regressions. This chapter is a working guide to the testing tools of the ecosystem,
each shown with a test that runs in this repository.

| Question the test answers | Tool | Example in this repo |
|---|---|---|
| Does this function do what it says? | Unit tests (`#[test]` in the module) | every crate |
| Does the public API work end to end? | Integration tests (`tests/`) | all applications |
| Is the documented example still correct? | Doctests | `examples/*`, `crates/*` |
| Is misuse *rejected at compile time*? | `compile_fail` doctests | `examples/intermediate`, `examples/macros` |
| Does it hold for inputs I didn't think of? | Property tests (`proptest`) | ttl-cache, scheduler, dataproc |
| Is the parallel version the same as the simple one? | Differential tests | dataproc, ttl-cache |
| Is my lock-free code correct under *every* interleaving? | Loom | `examples/concurrency/tests/loom.rs` |
| Is my `unsafe` code free of undefined behaviour? | Miri | `examples/unsafe-rust` |
| Does it work against the real database? | Testcontainers | `applications/job-queue` |
| Does timing logic work without waiting? | Tokio's paused clock | scheduler, async-patterns |
| Does arbitrary input crash it? | Fuzzing (cargo-fuzz, nightly) | see [Fuzzing](#fuzzing) |
| Is it fast enough? | Criterion benchmarks | `benchmarks/` ([chapter 10](../10-performance/README.md)) |

## Terminology

- **Unit test:** tests one module from the inside; can access private items.
- **Integration test:** a separate crate in `tests/` that sees only the public API.
- **Oracle:** whatever tells the test the right answer: a literal, a reference implementation,
  an invariant.
- **Property:** a statement that must hold for *all* inputs from a generator.
- **Shrinking:** after a failure, the property-test framework searches for the smallest failing input.
- **Flaky test:** passes and fails without a code change, usually because of timing or shared state.

## Layout and conventions (guarantee: Cargo behaviour)

```text
src/lib.rs           #[cfg(test)] mod tests { … }   unit tests, compiled only for `cargo test`
tests/api.rs         one integration-test crate per file
tests/common/mod.rs  shared helpers (a module, not a test crate)
benches/             Criterion benchmarks (harness = false)
examples/            `cargo test` compiles them, so they can't rot
```

Conventions used across this repository (*recommendation*):

- Test names state the behaviour: `reject_budget_aborts_without_touching_the_previous_output`,
  not `test_rejects`.
- `expect("what was expected")` instead of `unwrap()` in tests: the panic message says what broke.
  The workspace lint `clippy::unwrap_used` is relaxed for tests only.
- Each bug fix comes with a regression test that names the bug in its doc comment
  (AGENTS.md rule 24). Examples: `oversized_records_are_rejected_without_buffering_them` (dataproc),
  `lease_tokens_fence_claims_of_the_same_worker` (job-queue).
- Tests own their resources: `tempfile::tempdir()` per test, a container per test, a random port
  per server. Tests run in parallel by default, and shared fixed paths or ports make them flaky.

## Compile-fail tests: testing the type system

When the API's safety comes from types (newtypes, typestate, sealed traits, borrow rules), the
important test is that wrong code **doesn't compile**. Rustdoc's `compile_fail` attribute (with an
optional error code) does this without extra dependencies. From `examples/intermediate/src/type_driven.rs`:

```text
/// ```compile_fail,E0308
/// use intermediate_examples::type_driven::{Length, Meters, Feet};
/// let m: Length<Meters> = Length::new(1.0);
/// let f: Length<Feet> = Length::new(1.0);
/// let _ = m + f; // error[E0308]: mismatched types
/// ```
```

Pin the error code. A `compile_fail` test without one also passes when the snippet fails for an
unrelated reason, such as a typo in an import. Caveat (*implementation detail*, verified here):
only **nightly** rustdoc checks the code; stable rustdoc only checks that compilation fails. Run
the doctests on nightly now and then (`cargo +nightly test --doc`) to enforce the codes. For a whole matrix of expected compiler messages,
the `trybuild` crate compares full diagnostics. It's worth it for proc-macro crates; this repo's
derive macro uses plain `compile_fail` doctests (`examples/macros/src/lib.rs`).

## Property-based testing with proptest

A property test states what must be true and lets the framework generate hundreds of inputs,
then shrinks any failure to a minimal case. The most productive property is often **"behaves like
a simple model"**. The sharded, TTL-aware cache in `applications/ttl-cache` is checked against a
`VecDeque`-based LRU reference:

```rust,ignore
{{#include ../../applications/ttl-cache/tests/model.rs}}
```

Patterns worth knowing:

| Property kind | Example |
|---|---|
| Model / reference | the cache above; dataproc vs a sequential filter |
| Brute-force oracle | cron `next_after` equals a minute-by-minute scan (scheduler, `tests/cron_props.rs`) |
| Invariant | output sorted; counters add up; never more than `capacity` items |
| Idempotence | applying twice equals applying once (recovery, normalization) |
| Metamorphic | adding a non-matching row doesn't change an aggregate |

Practicalities (*recommendation*):
- Keep the case count reasonable for CI (`ProptestConfig::with_cases(48)` for expensive cases).
- proptest saves failing seeds in `proptest-regressions/`. Commit them: they're free regression tests.
- Generate *structured* inputs (operations, valid-ish records) instead of raw bytes. Raw bytes
  mostly exercise the first validation check.

## Differential testing: parallel vs sequential

Parallel code is easy to get subtly wrong: ordering, lost batches, double counting. Compare it with
a trivial sequential implementation over random data **and random configuration**. dataproc's test
varies worker count, batch size and window size, so the bugs that only appear with a batch of 1
or a window of 1 get found:

```rust,ignore
{{#include ../../applications/dataproc/tests/pipeline.rs:differential_proptest}}
```

Two more differential checks in that crate: a byte-for-byte comparison of 1 worker vs 8 workers on
20 000 rows, and aggregates checked against an independent reference written in a few lines of
plain Rust.

## Testing async code

### Tests on a runtime

`#[tokio::test]` builds a current-thread runtime per test.
`#[tokio::test(flavor = "multi_thread", worker_threads = 4)]` exercises real parallelism, but
makes timing non-deterministic.

### Time without waiting: the paused clock

Anything with timeouts, intervals, retries or backoff should not be tested with real sleeps:
the tests become slow and flaky. With `start_paused = true` (Tokio feature `test-util`), Tokio's
clock only advances when every task is idle. A 35-second scenario runs in milliseconds and the
timing is exact:

```rust,ignore
{{#include ../../applications/scheduler/tests/scheduling.rs:paused_clock}}
```

Limits (*implementation detail*): the paused clock controls `tokio::time` only. It doesn't affect
`std::time::Instant::now()`, `SystemTime`, OS timeouts or a database's `now()`. That's why the
job-queue tests use real time (next section). Code meant to be testable this way should take time
from `tokio::time`.

### Polling observable state instead of sleeping

When real time is unavoidable, never `sleep(fixed); assert!(…)`. Poll the observable condition with
a deadline, which is both faster and more robust:

```rust,ignore
{{#include ../../applications/job-queue/tests/jobs.rs:eventually}}
```

## Integration tests against real dependencies: Testcontainers

Mocks of a database test your assumptions about the database. Locking (`FOR UPDATE SKIP LOCKED`),
constraint violations, transaction isolation and `LISTEN/NOTIFY` have to be tested against the
real thing. The job-queue tests start PostgreSQL 17 in Docker per test with `testcontainers-modules`:

```rust,ignore
{{#include ../../applications/job-queue/tests/jobs.rs:testcontainers}}
```

Practicalities:
- A container per test isolates tests completely, at the cost of a container start per test. A shared
  container with a schema per test is faster but needs more cleanup discipline.
- Provide an explicit opt-out (`SKIP_DOCKER_TESTS=1`) that *prints* that it skipped. A test that
  silently passes without Docker is worse than one that fails.
- This found real bugs here: a fencing bug only visible with two claims of the same job by one
  worker, and a heartbeat bug that reported every lease as lost (job-queue TESTING.md).

The rest-api tests use the same setup and drive the real router over HTTP on a random local port
(`127.0.0.1:0`). Where a real dependency is cheap, no container is needed: `bookmarks` tests run
against an in-memory SQLite database, and the reverse-proxy, notifier, ws-chat and tcp-kv tests
start real servers on random ports in the test process. Prefer such real implementations over
trait mocks (AGENTS.md rule 14).

## Model checking concurrency with Loom

A normal test of lock-free code runs one interleaving, usually the same one. Loom runs the closure
under every interleaving (and every value a load is allowed to return under the C++20 memory model
that Rust uses), with bounded exploration:

```rust,ignore
{{#include ../../examples/concurrency/tests/loom.rs:loom_model}}
```

The same file contains a `should_panic` test proving that Loom **finds** the bug when the
publication uses `Relaxed` ordering, a bug that passes native tests on most hardware. Setup:

```text
RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release
```

The code under test switches between `std::sync` and `loom::sync` with `#[cfg(loom)]`. Keep models
small: the state space grows exponentially with threads and operations.

## Detecting undefined behaviour with Miri

Miri interprets MIR and checks every operation of `unsafe` code against Rust's rules: out-of-bounds
access, use after free, invalid values, aliasing violations (Stacked/Tree Borrows), data races and
leaks. It needs nightly:

```text
rustup +nightly component add miri
cargo +nightly miri test -p unsafe-rust
```

In this repository, Miri passes on all of `examples/unsafe-rust`. In a scratch experiment
(VERIFICATION.md) it caught three seeded bugs that **passed natively**: overlapping `&mut`, use
after free, and an out-of-bounds read.

Limits: Miri is an interpreter and orders of magnitude slower than native code, can't call most foreign functions (FFI, many system
calls), and only checks the paths your tests execute. Run it on the unsafe crate's tests in CI
(the `miri` job), not on the whole workspace.

## Fuzzing

Coverage-guided fuzzing (`cargo fuzz`, libFuzzer, nightly) mutates inputs to reach new code
paths. It's the right tool for parsers and decoders of untrusted data. A fuzz target is a function
from bytes (or `arbitrary` structured input) to "no panic, invariants hold":

```text
#![no_main]
libfuzzer_sys::fuzz_target!(|q: &str| {
    let _ = search_engine::Query::parse(q); // errors are fine; panics are findings
});
```

During this project, five such targets were run for 60 seconds each and found no crashes: cron
expressions, topic patterns, the search query parser, kvdb log recovery, and dataproc CSV
ingestion (VERIFICATION.md). At the maintainer's request they're not kept in the repository, so
treat that as a one-off result, not continuous coverage. A sustained setup keeps targets in an
isolated `fuzz/` workspace, a committed corpus, and a scheduled CI job.

Assert *invariants*, not just "no panic". For example: recovery is idempotent; every record is
counted exactly once; the computed next fire time is in the future and matches.

## Testing error paths and failure

Most production incidents are in error paths, which happy-path tests never run. Techniques used here:

| Failure | How it's tested |
|---|---|
| Crash mid-write | kvdb: truncate the last record at every byte and reopen; bit flips and absurd lengths stop recovery safely |
| Process killed while holding work | job-queue: SIGKILL a worker in Docker, check that leases are reaped (DEPLOYMENT.md record) |
| Bad input beyond a budget | dataproc: previous output untouched, rejects file written |
| Upstream down or slow | reverse-proxy: dead upstreams are ejected (connect failures retried, since nothing was sent); timeouts give 504 and are never retried |
| Panics in worker threads | dataproc: drop guard aborts the pipeline instead of hanging |
| Body too large | rest-api: 413 (this was a real bug; it returned 400) |

## Flaky tests

A flaky test is a bug in the test or the code. Never retry it into passing. Usual causes in Rust:

1. Real sleeps and timing assumptions → paused clock or polling with a deadline.
2. Shared fixed resources (ports, paths, env vars, global loggers) → per-test resources.
   `try_init()` for global subscribers.
3. Iteration order of `HashMap` → sort before comparing, or use `BTreeMap`.
4. Thread scheduling → Loom for primitives; designs that don't depend on order for the rest.

Running the suite repeatedly (`for i in $(seq 20); do cargo test -q || break; done`) is cheap
insurance after touching concurrent code; job-queue's TESTING.md records such runs.

## Coverage

`cargo llvm-cov` (needs the `llvm-tools-preview` component) reports line and branch coverage.
Coverage shows what is *not* tested. It doesn't show that what's executed is checked. This
repository doesn't gate on a coverage percentage (*recommendation*: review uncovered error paths
instead).

## Checklist

- [ ] Every public function has a test or a doctest; every bug fix has a regression test
- [ ] Type-level guarantees have `compile_fail` tests with error codes
- [ ] Parsers and data transformations have property tests against a model
- [ ] Parallel code is compared with a sequential reference under random configuration
- [ ] Time-based async code uses the paused clock
- [ ] Database code is tested against the real database
- [ ] Atomics and custom synchronization have Loom models
- [ ] `unsafe` code passes Miri
- [ ] Untrusted-input parsers have been fuzzed
- [ ] Error and crash paths are tested, not only happy paths

## Related

- [Concurrency](../08-concurrency/README.md): the primitives the Loom models check
- [Unsafe Rust](../11-unsafe-rust/README.md): the code Miri checks
- [Async patterns](../09-async-programming/patterns.md): cancellation and timeouts under test
- [Benchmarks](../10-performance/benchmarks.md): performance testing with measurement discipline
