# Verification Log

Every entry is a command that was **actually executed**, with its real exit status. Nothing here
is inferred.

## Environment (Execution 1, 2026-12-12)

| Item | Value |
|---|---|
| Hardware | Apple M5, 10 logical CPUs, 24 GiB RAM, `hw.cachelinesize` = 128 |
| OS | macOS 26.5.2 (build 25F84), `aarch64-apple-darwin` |
| Toolchain | rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1 (3acc79c0c 2026-11-05), stable |
| Edition | 2024 |
| Tools | mdbook v0.5.4, cargo-deny, cargo-audit (Homebrew); clippy and rustfmt from rustup |

## Root workspace gate (Execution 1, final run)

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo fmt --all -- --check` | 0 | No formatting differences |
| 2 | `cargo check --workspace --all-targets --locked` | 0 | — |
| 3 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | Zero warnings with the workspace lint set |
| 4 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 0 | 8 crate docs generated |
| 5 | `cargo build --workspace --release --locked` | 0 | `target/release/todo` = 1,276,136 bytes (release profile with `line-tables-only` debuginfo) |
| 6 | `cargo test --workspace --locked` | 0 | **93 passed, 0 failed, 0 ignored** (unit + integration + property + doctests) |
| 7 | `cargo test --workspace --doc --locked` | 0 | Includes **8 `compile_fail` doctests**, all passing (see list below) |
| 8 | `cargo deny check` | 0 | advisories ok, bans ok, licenses ok, sources ok (warnings: 5 allowed licences not yet used) |
| 9 | `cargo audit` | 0 | 80 dependencies scanned against 1,641 advisories; no vulnerabilities reported |
| 10 | `mdbook build book` | 0 | HTML at `book/build/`; includes resolved (checked: `pub fn sum_to` present in the fundamentals page; no raw `ANCHOR` markers) |
| 11 | `mdbook test book` | 0 | All inline Rust snippets compile and run. Sanity check: a scratch book with a deliberately wrong snippet made `mdbook test` exit 101 |
| 12 | `rustdoc --edition 2024 --test AGENTS.md` | 0 | 1 passed |

### compile_fail doctests (all `ok`)

- `examples/intermediate/src/ownership.rs`: E0382 use after move, E0502 shared+mutable, E0515 return ref to local, E0507 move out of borrow
- `examples/intermediate/src/lifetimes.rs`: E0597 does not live long enough
- `examples/intermediate/src/type_driven.rs`: E0308 mixing `Length<Meters>` + `Length<Feet>`
- `patterns/rust-specific/src/typestate.rs`: E0599 `approve` on `Order<Draft>`
- `patterns/rust-specific/src/sealed.rs`: E0277 implementing a sealed trait downstream

Limitation: stable rustdoc checks that compilation fails, **not** which error code (D-008).
E0382 and E0502 were additionally reproduced with `rustc --edition 2024`, and their output is
quoted verbatim in `docs/05-ownership-borrowing`.

## Experiments executed

| Experiment | Command | Observed |
|---|---|---|
| Memory layout | `cargo run -p memory-layout` | Table reproduced in `docs/04-memory-management` ("Measured layouts") |
| Beginner tour | `cargo run -p beginner-examples --example tour` | Runs; output matches the unit tests |
| Iterator vs loop codegen | `rustc --edition 2024 --crate-type=lib -O --emit=asm,llvm-ir,mir zc.rs` and `-C opt-level=0` | `-O`: both 72 asm lines, NEON-vectorized, bodies identical except two reordered instructions; O0: `sum_iter` = 2 un-inlined calls. Instruction comparison only, **not a timing benchmark** |
| Compiler errors | `rustc --edition 2024 e1.rs / e2.rs` | Verbatim E0382/E0502 output captured |

## Issues found and fixed during verification

| Issue | Fix |
|---|---|
| `chain()` lifetime error (closure borrowed `&&dyn Error`) | Pattern `|&e| e.source()` |
| `clap` `env` attribute needs the `env` feature | Added to the workspace dependency |
| `clippy::redundant_guards` on `code @ 300..=399 if code == 304` | Literal arm `304 =>` and a non-redundant guard example |
| `clippy::let_and_return` on a mutex guard read | Removed the `let` (edition 2024 tail-expression temporary scope) |
| Wrong test expectation in `find_pair_with_sum` | Corrected the expectation; documented first-pair semantics |
| Beginner test took 21 s (`sum_to(u32::MAX)` in debug) | Uses n = 1,000,000; the suite now runs in 0.01 s |
| Over-strong layout assertions (wide pointer = 2 words; `repr(Rust)` upper bound) | Reduced to documented guarantees (D-009) |
| A literal `{{#include}}` in docs was expanded by mdBook | Escaped with a backslash |

## Not executed (yet)

- GitHub Actions CI (no remote repository); the MSRV 1.88 job has not run.
- `cargo miri test` (no unsafe code yet; Miri needs a nightly toolchain).
- `cargo fuzz` (no fuzz targets yet).
- Windows and Linux builds (only macOS aarch64 was run locally).
- Link checking of external URLs.

---

## Execution 2 (2026-12-13)

Same machine and toolchain as Execution 1 (Apple M5, macOS 26.5.2, rustc 1.100.1).
New dependencies (versions from `cargo info` on 2026-12-13): tokio 1.54.2, tokio-util 0.7.20,
rayon 1.12.0, criterion 0.8.2, loom 0.7.3.

### Root workspace gate (final run of Execution 2)

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo fmt --all -- --check` | 0 | Clean |
| 2 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | Zero warnings (11 packages, including benches) |
| 3 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 0 | 12 crate docs |
| 4 | `cargo build --workspace --release --locked` | 0 | — |
| 5 | `cargo test --workspace --locked` | 0 | **150 passed, 0 failed, 0 ignored** (93 before + 57 new) |
| 6 | `cargo deny check` | 0 | advisories/bans/licenses/sources ok; warnings: duplicate `windows-sys`/`windows-link`, 4 unused licence allowances |
| 7 | `cargo audit` | 0 | 145 dependencies scanned; no vulnerabilities reported |
| 8 | `mdbook build book` | 0 | New chapters render; includes resolved (0 raw `{{#include}}`, 0 `ANCHOR` in 08/09 pages) |
| 9 | `mdbook test book` | 0 | All inline snippets compile |
| 10 | `rustdoc --edition 2024 --test AGENTS.md` | 0 | 1 passed |

### Additional checks

| Check | Command | Result |
|---|---|---|
| Loom model checks | `RUSTFLAGS="--cfg loom" CARGO_TARGET_DIR=target/loom cargo test -p concurrency-examples --test loom --release` | 3 passed: Release/Acquire publication correct; **Relaxed publication bug detected** (`should_panic(expected = "stale read")`); Relaxed counter loses no increments. About 15 s wall time |
| Flakiness | 15 consecutive runs of `cargo test -q -p async-patterns -p async-internals -p concurrency-examples` | 0 failures |
| Future sizes | `cargo run -p async-internals --example sizes` (debug and `--release`) | 1026 / 8 / 80 / 40 bytes (identical in both profiles) |
| Benchmarks | `cargo bench -p benchmarks`, then a second run of `--bench memory -- "id_checksum\|total_mass"` | 21 benchmarks measured; results in `docs/10-performance/benchmarks.md` |
| Vectorization | `cargo rustc --release -p benchmarks --lib -- --emit=asm -C codegen-units=1` | `total_mass_*`: scalar `fadd d`; `id_checksum_soa`: vector `add.2d`; `id_checksum_aos`: scalar |

### Issues found and fixed during Execution 2

| Issue | Fix |
|---|---|
| Workspace failed to load because members were listed before they existed | Members added incrementally |
| `Join` future not `Unpin` (it stores `!Unpin`-able outputs) → E0596 | Sound manual `impl Unpin`, with the reasoning documented |
| `clippy::unwrap_used` in an integration-test helper function | `expect("reason")` |
| `semicolon_if_nothing_returned` in a bench closure | Fixed |
| Bench-only crates were listed as normal dependencies (unused-dependency warning) | Moved to `dev-dependencies` |
| AoS/SoA showed no difference (contrary to expectation) | Investigated: float reductions are not vectorized. Added an integer variant: 5–7.6× SoA win, confirmed in the assembly |
| Mis-attributed "10–100 µs" blocking guideline | Attributed to its actual source (a Tokio maintainer's blog post) |

---

## Execution 3 (2026-12-13)

Same machine. Added: nightly toolchain `rustc 1.102.0-nightly (cb1dc3302 2026-12-11)` with Miri
(only for Miri); Apple clang 21.0.0 (for the FFI crate). New dependencies (versions from
`cargo info`): cc 1.14.0; proc-macro2 1.0.107, quote 1.0.47, syn 3.0.10 (all three already in the
lockfile).

### Root workspace gate

| # | Command | Exit | Result |
|---|---|---|---|
| 1 | `cargo fmt --all -- --check` | 0 | Clean |
| 2 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | Zero warnings |
| 3 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 0 | — |
| 4 | `cargo build --workspace --release --locked` | 0 | — |
| 5 | `cargo test --workspace --locked` | 0 | **202 passed, 0 failed, 1 ignored** (the ignored one is a `no_run`-style `ignore` doc example of installing a global allocator) |
| 6 | `cargo deny check` | 0 | ok; same duplicate warnings as before |
| 7 | `cargo audit` | 0 | 151 dependencies; no vulnerabilities reported |
| 8 | `mdbook build book` / `mdbook test book` | 0 / 0 | New chapters 07, 10 (README), 11, 12, 32, 04/allocations render; includes resolved |
| 9 | `rustdoc --edition 2024 --test AGENTS.md` | 0 | 1 passed |
| 10 | `cargo +nightly miri test -p unsafe-rust` | 0 | 12 unit + 1 integration passed; no UB reported |

### Additional checks

| Check | Result |
|---|---|
| Miri detects seeded bugs (scratch crate, not in the repo) | Overlapping `&mut` (passes natively) → Stacked Borrows error; use after free → "has been freed"; OOB read (passes natively) → "beyond the end of the allocation" |
| `compile_fail` doctests in `macros-examples` fail for the intended reason (scratch crate) | "RedactedDebug supports only structs"; "expected `#[redact]` without arguments"; "no rules expected `,`" |
| `leaks --atExit` on the FFI unit-test binary (7 tests; the panic test skipped) | 0 leaks, 0 bytes |
| ASan (`-Zsanitizer=address`, `CFLAGS=-fsanitize=address`) | **Could not run**: link error `___asan_version_mismatch_check_apple_clang_2100` |
| `rustc --edition 2024` probe of a temporary-`CString` pointer | Lint `dangling_pointers_from_temporaries` fires by default (used in docs/32) |
| `cargo run -p allocation-analysis` (debug) vs `--release` | Byte-identical output (md5 `eb3d4f5e…`) |
| `cargo bench -p benchmarks --bench false_sharing` (×2, plus 1 exploratory) | Same line ≈ 9.3–10.0 ms; 64 B ≈ 1.7–2.2 ms; 128 B ≈ 1.7–2.7 ms |
| todo-cli binary size across profiles | release 1,276,136 B → release-small 469,760 B (table in docs/10-performance/README.md); both binaries run `--help` |

### Phase 6 additions (same execution)

| Check | Result |
|---|---|
| `cargo test --workspace --locked` after patterns, hexagonal, docs 13/15/16 | **225 passed, 0 failed, 1 ignored** |
| clippy `-D warnings`, `cargo doc -D warnings`, fmt, deny, mdbook build/test | All exit 0 |
| `book.toml` had no `[rust] edition`; mdbook compiled snippets as 2015 | Set to 2024; probe confirmed (`async fn` snippet: exit 0 with 2024, 101 with 2015); all chapters still pass |
| `rustdoc --edition 2024 --test docs/16-anti-patterns/README.md` | 45 + 1 (compile_fail) passed |

### Issues found and fixed

| Issue | Fix |
|---|---|
| `u32 + i32` type errors in allocation-analysis closures | Explicit `u32` closure parameter and range types |
| Placeholder derive in the FFI `AllocError` (would not compile) | Replaced with explicit `Display` + `Error` impls before the first build |
| `missing_docs` on raw FFI declarations | One-line docs pointing at the C header contract |
| `unreachable_pub` from a `pub` newtype inside a test module | Declared without visibility |
| `dead_code` on `#[redact]` fields (custom derives don't get std `Debug`'s exemption) | Tests read the fields; documented in docs/12 |
| Lint name in docs/32 initially listed a non-current Clippy lint | Replaced by the rustc lint observed in a probe |

### Templates and decision guides (Execution 3, continued)

New tools used: Docker 28.5.1 (Docker Desktop), Node v24.10.0, wasm-bindgen-cli 0.2.130 (installed with
`cargo install --locked`), rustup targets `wasm32-unknown-unknown` and `thumbv7em-none-eabihf`, rustup
component `llvm-tools`. New template dependencies (all versions from `cargo info`, 2026-12-13): axum 0.8.9,
tower 0.5.3, tower-http 0.7.1, tracing 0.1.44, tracing-subscriber 0.3.23, http-body-util 0.1.5,
wasm-bindgen 0.2.130, cortex-m 0.7.10, cortex-m-rt 0.7.7, panic-halt 1.0.0, eframe 0.38.0 (MSRV 1.95).
APIs were checked in the downloaded sources before use (axum `serve`/`with_graceful_shutdown`/`IntoFuture`,
`JsonRejection::status/body_text`; tower-http `TimeoutLayer::new` deprecated → `with_status_code`;
request-id layers; `JsError::new`; cortex-m `SYST`; eframe 0.38 `App::ui` (not `update`), egui
`CentralPanel::show(ui, ..)` (`show_inside` deprecated)).

| Check | Result |
|---|---|
| `env -i ... scripts/verify-templates.sh` (fmt, clippy -D warnings, tests with --locked, target builds) | exit 0, "all templates OK" |
| api-template binary: start, `POST /notes`, `GET /notes/99`, SIGTERM | 201 JSON, 404, "shut down cleanly", exit 0 |
| microservice-template `docker build` + `docker run` | 13,502,946-byte image, `User=nonroot:nonroot`, HEALTHCHECK → healthy, `x-request-id` returned, no `/bin/sh` in image, `docker stop` → "drained cleanly", exit 0 |
| wasm-template release `.wasm` | 53,183 bytes; `wasm-bindgen --target nodejs` + Node: wrapText OK, error thrown as JS `Error`, `Stats` getters OK |
| embedded-template `cargo fw` | ARM ELF; `llvm-size -A`: `.vector_table` 1024 B at 0x08000000, `.text` 212 B, `.bss` 4 B at 0x20000000. Not run on hardware or QEMU (not installed) |
| desktop-template debug binary | Window process alive after 4 s on macOS, no log output; killed. UI interaction not tested |
| `python3 scripts/check-book-links.py` | 733 internal links in 30 pages, 0 broken. Negative test: injected bad anchor and bad file link both reported |

Template bugs found and fixed before verification: API `JsonRejection` mapped to 400 (lost axum's 413/422)
→ status preserved; microservice `/health` leaked memory via `Box::leak` per request → owned `String`;
library `TryFrom` reported non-canonical input as `Empty` → `NotCanonical` variant; clippy
`manual_is_multiple_of`, `empty_loop`, `needless_pass_by_value` fixes.

### Beginner applications + root gate (Execution 3, checkpoint 2, 2026-12-13)

Toolchain: rustc 1.100.1 stable, aarch64-apple-darwin (macOS 26). No new dependencies (workspace
versions reused: anyhow, clap, serde, serde_json, thiserror, proptest, tempfile).

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | 282 passed, 0 failed, 1 ignored |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `mdbook build book` / `mdbook test book` | OK / OK |
| `python3 scripts/check-book-links.py` | 733 links, 0 broken |

Per-app tests (unit + doctest + CLI e2e + property): calculator 11, unit-converter 7, text-analyzer 8,
json-query 6, file-organizer 5, contacts 9, expenses 12. Notable checks: calculator rejects 10,000-deep
nesting with `TooDeep` (no stack overflow, debug build); text-analyzer returns `InvalidData` on invalid
UTF-8; file-organizer never overwrites and undo restores the original tree; contacts CSV write/parse
round-trips under proptest; expenses `Money` display/parse round-trips for all i64 except MIN, and
`Date::from_unix_days` matches hand-computed dates (1969-12-31, 2000-02-29, 2024-02-29, 2024-10-04).

### Intermediate apps, part 1 (Execution 3, 2026-12-13)

New dependency: rusqlite 0.40.2 (`bundled`), picked by the MSRV-aware resolver.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | 304 passed, 0 failed, 1 ignored |
| `cargo deny check` | **FAILED**: advisories, RUSTSEC-2026-0459 (bundled C SQLite in libsqlite3-sys). Bans, licenses and sources OK. Not suppressed; open |
| `cargo test -p tcp-kv --test server` ×5 | 4/4 passed every run (no sleeps in tests) |

A test found a real bug in log-analyzer: `Histogram::upper` overflowed for the top bucket. Fixed by regrouping the arithmetic; the regression test is `histogram_buckets_are_monotonic_and_bounded_error`.

**Advisory resolved (same day).** Upgraded to rusqlite 0.44.0 (libsqlite3-sys 0.41.0, SQLite ≥ 3.54); workspace
MSRV is now 1.89 (D-023). `cargo test -p bookmarks`: 6 passed. `cargo deny check`: advisories, bans, licenses, sources OK.

### Intermediate apps complete (Execution 3, 2026-12-13)

New dependencies (versions from `cargo info`, 2026-12-13): toml 1.2.3, axum 0.8.9 (`ws`), futures-util 0.3.34,
tokio-tungstenite 0.29.x (same major as axum's internal copy; no duplicate in `cargo tree -d`),
reqwest 0.13.5 (rustls), rusqlite 0.44.0. Toolchain 1.89.0 installed (minimal profile) for the MSRV check.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | OK (after fixing drift from one `sed` edit) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | 330 passed, 0 failed, 1 ignored |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `cargo +1.89 check --workspace --all-targets --locked` | OK (first real MSRV verification) |
| network tests (`tcp-kv`, `ws-chat`, `downloader`, `job-processor`), run 3–5 times each | all passed every run |

Findings while writing the apps (all fixed before recording):
- job-processor: shutdown could never drain, because internal `Processor` clones kept the channel open.
  Fixed with an explicit `closing` signal. The concurrency test first reported a false violation:
  a counter decremented after `.await` never ran when a timeout dropped the future. Fixed with a drop guard.
- config-tool: semantic validation was skipped whenever an unknown key existed, contradicting
  "report all problems". Fixed, with a test.
- downloader: the injected mid-stream failure arrived before hyper flushed the first half, so the resume
  path was untested. The server now pauses before failing; the test asserts exactly one Range request
  and a byte-identical file.
- `AtomicU32::fetch_update` is deprecated on 1.100, and its replacement `try_update` is newer than the MSRV,
  so the tests use an explicit `compare_exchange` loop.

### Advanced apps complete (Execution 3, 2026-12-13)

New direct dependencies (both already compiled for other members; D-025): `http-body-util` 0.1.5,
`aws-lc-rs` 1.20.0. APIs checked in the crate sources before use: axum 0.8.9 `body::to_bytes`,
`into_make_service_with_connect_info`, `serve::with_graceful_shutdown`; reqwest 0.13.5 `read_timeout`,
`no_proxy`, `bytes_stream`, `Body::wrap_stream`, and the default `Accept: */*` merge; tokio-util 0.7.20
`cancelled_owned`; aws-lc-rs 1.20.0 `hmac`; std's Apple `sync_data` → `F_FULLFSYNC` (rust-src).

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | 401 passed, 0 failed, 1 ignored |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `cargo +1.89 check --workspace --all-targets --locked` (CARGO_TARGET_DIR=target/msrv) | OK |
| network and timing tests (reverse-proxy ×5, notifier ×5, dataflow ×3, scheduler ×3, ttl-cache, metrics-collector ×3) | all passed every run |
| `cargo tree -i ring@0.17.14` after switching the notifier to aws-lc-rs | nothing compiles ring |

Benchmarks run (Apple M5, 10 cores, macOS 26, rustc 1.100.1, `--release`; results in each README):
`kvdb bench` (Sync::Never and Sync::Always), `ttl-cache --example contention` (×2),
`search` on `docs/` (28 files), `dataflow --example compare` (×2), `reverse-proxy --example overhead` (×3),
`metrics-collector --example throughput` (×2). Results that contradict naive expectations are reported:
dataflow is ~700× slower than a loop for tiny items until batched, and batching was slower when there were fewer
batches than workers; one shared lock made the metrics collector 4× slower with 10 threads; 68–70 % UDP loss under a burst.

Bugs found by the new tests (all fixed, each with a regression test):
- search-engine: `search(q, usize::MAX)` overflowed `k + 1` (proptest found it).
- ttl-cache: a panicking single-flight loader stranded waiting threads forever (drop guard added).
- scheduler: shutdown aborted the wrapper task, but the job ran in a detached inner task and kept running (abort-on-drop guard).
- scheduler: finished one-shot jobs lost their stats.
- metrics-collector: `quantile(0)` / `quantile(1)` returned bucket midpoints although min/max are exact.
- notifier: a test assumption (queue capacity applies to every subscriber), corrected in the test.

### Production application A: rest-api (Execution 3, 2026-12-13)

Standalone workspace (D-026). New dependencies, versions from `cargo info` (2026-12-13): sqlx 0.8.6
(0.9.1 needs Rust 1.94), argon2 0.5.3, tower-http 0.6.11 (already in the root lockfile), tracing 0.1.44,
tracing-subscriber 0.3.23, uuid 1.29.3, time 0.3.55, testcontainers-modules 0.15.0 (aws-lc-rs backend).
APIs checked in sources: password-hash 0.5 `SaltString::encode_b64`, `Salt::RECOMMENDED_LENGTH`;
sqlx `PgPoolOptions::{max_connections, acquire_timeout}`, `migrate!`, `is_unique_violation`,
migration advisory lock (`pg_advisory_lock`, locking on by default); tower-http `SetRequestIdLayer`,
`PropagateRequestIdLayer`, `TimeoutLayer::with_status_code`; testcontainers `with_tag`, `get_host_port_ipv4`.

| Command (in `applications/rest-api`) | Result |
|---|---|
| `cargo fmt -- --check`, `cargo clippy --all-targets --locked -- -D warnings` | OK |
| `cargo test --locked` (Docker 28.5.1, postgres:17-alpine), 3 consecutive runs + once in the script | 8 unit + 8 integration passed every run |
| `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` | OK |
| `cargo +1.89 check --all-targets --locked` | OK |
| `cargo deny check` (local deny.toml: root policy + `webpki-roots` data-license exception) | all OK |
| `docker build` | 23.3 MB, user nonroot:nonroot, HEALTHCHECK set, no credentials in `docker history` |
| `docker compose up` + curl (register, login, create, list, 401 with request id) | as expected; JSON logs carry request_id; 0 log lines with token, password or DB secret |
| `docker compose stop api` | exit 0, `shutdown requested: draining` → `stopped` |
| `cargo run --release --example load` (×2) | results in rest-api/PERFORMANCE.md |
| `scripts/verify-production.sh` | all production apps OK |

Bug found by the tests: the body limit surfaced as `400 invalid_body` through the JSON extractor; now
413 `payload_too_large` (regression test). Corrected during writing: a load scenario that could only
fail (removed), and an Argon2 timing claim (30 ms → ~15–17 ms derived from measured throughput).

### Production application B: job-queue (Execution 3, 2026-12-13)

Standalone workspace (D-026, D-027); dependency versions as rest-api plus tokio-util 0.7.20 (already in
the root lockfile). APIs checked in sources: sqlx 0.8.6 `PgListener::{connect_with, listen, recv}` (recv
reconnects; cancel safety not documented, so notifications are treated as hints), `FromRow`
`#[sqlx(try_from)]`; tokio-util `CancellationToken::{child_token, is_cancelled, cancelled_owned}`;
aws-lc-rs `constant_time::verify_slices_are_equal`.

| Command (in `applications/job-queue`) | Result |
|---|---|
| `cargo fmt -- --check`, `cargo clippy --all-targets --locked -- -D warnings` | OK |
| `cargo test` (Docker, postgres:17-alpine) | 9 unit + 13 integration passed; after the fencing fix 16 consecutive passing runs (6 + 10) plus one in the script |
| `cargo +1.89 check --all-targets --locked` | OK |
| `scripts/verify-production.sh` (both apps: fmt, clippy, tests, rustdoc `-D warnings`, cargo deny, docker build) | all production apps OK |
| `docker build` | 23.8 MB, nonroot, no secrets in history |
| compose (db, api, 2 workers × 8, lease 10 s) + 200 × 1.5 s jobs + `docker kill -s KILL` one worker | 8 in-flight jobs reaped by the survivor; all 200 succeeded 30 s after the kill (192 attempts=1, 8 attempts=2) |
| `docker compose stop worker` with 8 jobs in flight, grace 15 s | 6 finished, 2 released (attempts 0), exit 0 after 16 s |
| `cargo run --release --example throughput` (×2) | results in job-queue/PERFORMANCE.md |

Bugs found: fencing by worker id (fixed with per-claim `lease_id`, regression test); the running-job
map was still keyed by job id after the first attempt at that fix (caught by the integration tests:
every heartbeat reported leases lost). One earlier 120-job timeout was not reproduced afterwards;
cause not proven (see job-queue/TESTING.md).

### Production application C: dataproc (Execution 3, 2026-12-13)

New dependency `csv` 1.4.0 (`cargo info`: MIT/Unlicense, rust-version 1.73). APIs checked in the crate
source: `ReaderBuilder::{delimiter, has_headers, flexible}`, `Reader::{byte_headers, read_byte_record,
position}`, `ByteRecord::{with_capacity, position, as_slice}`, `Writer::{write_field, write_record}` (an
empty iterator terminates the record, per its docs).

| Command | Result |
|---|---|
| `cargo test -p dataproc` | 9 unit + 9 integration (incl. 48-case proptest) passed; 3 consecutive runs, re-run after each change |
| `cargo fmt --all -- --check` | OK (after formatting an import order left in `notifier` by the earlier aws-lc-rs switch) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | 419 passed, 0 failed, 1 ignored |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `cargo +1.89 check --workspace --all-targets --locked` | OK |
| Benchmarks: `dproc gen` 2 M / 8 M rows, `dproc run` × workers 1/2/4/8, two runs each, `/usr/bin/time -l` | dataproc/PERFORMANCE.md |
| Profile: `/usr/bin/sample <pid> 1` | allocator time next to CSV tokenizing → `ByteRecord::with_capacity` → 8 M-row run 1.48 s → 0.50–0.56 s |

Bugs found: unbounded buffering of an NDJSON line without newline (fixed: `max_record_bytes`, regression
test); a wrong expectation in a new test (corruption kind of row 10), corrected in the test.

### Fuzzing (T-094, 2026-12-13): run, then removed at the user's request

cargo-fuzz 0.13.2 and libfuzzer-sys 0.4.13 on nightly; `cargo +nightly fuzz run <t> -- -max_total_time=60 -max_len=4096`:

| Target | Executions | Crashes |
|---|---|---|
| cron (parse; next_after is later, whole minute, matching) | 9 427 603 | 0 |
| topic (validation and matching rules) | 2 069 230 | 0 |
| search_query (parser) | 3 186 694 | 0 |
| kvdb_recovery (corrupt log opens; recovery idempotent) | 13 464 | 0 |
| dataproc_csv (no panic; reject accounting adds up) | 6 402 | 0 |

Afterwards, at the user's request, `fuzz/`, the cargo-fuzz binary and the downloaded crate sources
were deleted. These results can't be re-run from the repository.

### docs/17 testing handbook (T-090, 2026-12-13)

| Command | Result |
|---|---|
| `mdbook build book`, `mdbook test book` | OK (exit 0); the 5 anchored includes render |
| `python3 scripts/check-book-links.py` | 764 internal links in 31 pages OK |
| `cargo fmt --all -- --check`; `cargo test -p scheduler -p concurrency-examples -p dataproc` | OK after adding ANCHOR comments |
| job-queue: `cargo fmt -- --check`, `cargo check --tests` | OK |

While checking the chapter's claims against the code, three wrong statements in my draft were
corrected before publishing: rest-api tests use PostgreSQL, not SQLite; reverse-proxy *does*
retry connect failures; unsafe-rust has no property test.

### docs/19 security and docs/31 build/deployment (T-091, T-093, 2026-12-13)

| Command | Result |
|---|---|
| `cargo build --release -p dataproc`; `--profile release-small`; `stat -f %z` | 1 986 536 and 687 104 bytes; the small binary ran `dproc check` |
| `otool -L target/release-small/dproc` | libiconv, libSystem only |
| `mdbook build book`, `mdbook test book` | OK; includes render (Dockerfile, CI job, 5 Rust excerpts) |
| `python3 scripts/check-book-links.py` | 817 internal links in 33 pages OK |
| `ci.yml` parsed with PyYAML after adding anchor comments | OK |
| `cargo fmt --all -- --check`; `cargo test -p error-handling -p notifier`; rest-api `cargo fmt --check`, `cargo check --all-targets` | OK after adding ANCHOR comments |

Claims corrected during review: the hexagonal example has a `Sku` newtype (not Email/Username);
the crypto crate used here is aws-lc-rs (ring is named only as an alternative).

### docs/30 production engineering + crates/telemetry (T-092, 2026-12-13)

New root dependencies `tracing` 0.1.44 and `tracing-subscriber` 0.3.23 (json, env-filter): the
versions the standalone apps already use. APIs checked by compiling: `fmt().with_env_filter().with_writer()`,
`.json().flatten_event().with_current_span().with_span_list()`, `.compact()`, `EnvFilter::try_new`,
`subscriber::with_default`, `set_global_default`.

| Command | Result |
|---|---|
| `cargo clippy -p telemetry --all-targets -- -D warnings` | OK |
| `cargo test -p telemetry` | 3 unit + 2 integration passed (exact Prometheus output; 80 000 concurrent observations; JSON lines with span fields, filtering, redaction) |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `cargo +1.89 check -p telemetry --all-targets --locked` | OK |
| `mdbook build/test book`, link check | OK; 843 links in 34 pages |

### Std library guide and exercise solutions (T-023, T-024, 2026-12-13)

| Command | Result |
|---|---|
| `cargo clippy -p std-library-examples -p beginner-examples --all-targets -- -D warnings` | OK |
| `cargo test -p std-library-examples` | 5 passed |
| `cargo test -p beginner-examples` | 23 passed (3 new solution tests) |
| `mdbook build/test book`, link check | OK; 873 links in 36 pages |

A test assertion was tightened after reasoning about `HashMap::entry` key retention (`<= 2` → `== 1`)
and re-run.

### Domain chapters, game-loop, ml-basics, ecosystem notes (T-080, T-081, 2026-12-13)

| Command | Result |
|---|---|
| `cargo info <crate>` for 33 ecosystem crates (+ `crate@major` for 7 with pre-release latest) | versions and MSRVs recorded in docs/20–29 |
| `cargo clippy -p game-loop -p ml-basics --all-targets -- -D warnings` | OK |
| `cargo test -p game-loop -p ml-basics` | 2 + 2 passed (bit-identical simulation at 3 frame-rate patterns; regression recovers known function with MSE < 1e-6) |
| `mdbook build/test book`, link check | OK; 1050 links in 47 pages |

Claims corrected during review: ws-chat lagging readers skip messages with a notice (not dropped);
rest-api uses keyset pagination; job-queue's partial claim index covers `queued` rows; argon2 0.5.3
is the version in use.

### docs/18 debugging, docs/34 comparisons, docs/35 troubleshooting (2026-12-13)

| Command | Result |
|---|---|
| `mdbook test book -c Troubleshooting` (stable) | exit 0 |
| Same with one error code changed to a wrong one (stable) | **exit 0**: stable rustdoc doesn't check `compile_fail` error codes |
| Same with the wrong code on nightly (`RUSTUP_TOOLCHAIN=nightly`) | exit 101: nightly checks codes |
| Nightly, correct codes | exit 0; the original file was restored and re-checked |
| `RUSTUP_TOOLCHAIN=nightly mdbook test book` (whole book) | exit 0 |
| `cargo +nightly test --doc -p intermediate-examples -p macros-examples -p concurrency-examples` | all doctests passed (the repo's pinned codes are correct) |
| `mdbook build/test book` (stable), link check | OK; 1119 links in 50 pages |

The testing chapter's statement about pinned error codes was corrected accordingly.

### Final gate (T-100, 2026-12-13)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo test --workspace --locked` | exit 0: 436 passed, 0 failed, 1 ignored |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | exit 0 |
| `cargo deny check` | exit 0: advisories, bans, licenses, sources ok |
| `CARGO_TARGET_DIR=target/msrv cargo +1.89 check --workspace --all-targets --locked` | exit 0 |
| `RUSTFLAGS="--cfg loom" CARGO_TARGET_DIR=target/loom cargo test -p concurrency-examples --test loom --release` | 3 passed |
| `cargo +nightly miri test -p unsafe-rust` | 12 + 1 passed, 1 ignored doctest; no UB reported |
| `scripts/verify-templates.sh` | all templates OK |
| `scripts/verify-production.sh` | rest-api 8 + 8, job-queue 9 + 13 tests; deny ok; docker build OK ×2; "all production apps OK" |
| `mdbook build book`; `mdbook test book` (stable and `RUSTUP_TOOLCHAIN=nightly`) | exit 0 |
| `python3 scripts/check-book-links.py` | 1119 internal links in 50 pages |
