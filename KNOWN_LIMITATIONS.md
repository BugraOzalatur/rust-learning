# Known Limitations

## Scope (this is a multi-execution project)

- Large parts of the requested handbook are **not yet written**. `COVERAGE_MATRIX.md` is the
  authoritative per-topic status. Nothing listed as TODO there should be assumed to exist.
- Applications: only `todo-cli` (beginner) exists. The intermediate, advanced and
  production-oriented systems are planned.
- `examples/async-patterns/src/http.rs` is a deliberately minimal HTTP client (no TLS, chunked
  encoding or keep-alive); it is not for production (D-014).

## Verification gaps

- **Single platform.** Everything was validated only on macOS 26.5.2 / aarch64 with rustc
  1.100.1. Linux and Windows are covered by the CI matrix, which has **not run** (no remote).
- **MSRV 1.89**: `cargo +1.89 check --workspace --all-targets --locked` passes (2026-12-13); tests were not run on 1.89, only on the stable toolchain in VERIFICATION.md (D-007, D-023).
- **compile_fail doctests** verify that compilation fails, not the specific error code (D-008).
- **External links** in the docs were not crawled. They were written from knowledge of the sites'
  structure, and some deep anchors may be wrong. Planned: `lychee` or `mdbook-linkcheck` in CI.
- **Crate metadata** in `resources/crate-selection-guide.md` is a snapshot from 2026-12-12. A
  recent release date is not proof of active maintenance.
- **Production claims** in `docs/00-introduction/strengths.md` (Cloudflare, Discord, AWS, Google)
  cite public sources from memory; the specific URLs were not re-fetched in this execution.

## Benchmarks and timing

- Benchmarks ran on a non-isolated laptop (no CPU pinning, other apps running, power state not
  controlled). Run-to-run variation of ±10% was observed, with occasional much wider confidence
  intervals. Results describe one machine; see `docs/10-performance/benchmarks.md`.
- Some tests use the real clock (`async-internals` timers and `join`, the HTTP concurrency
  test) with generous bounds. They passed 15 consecutive runs locally, but loaded CI machines
  could still be slower than those bounds.
- Loom models are small (2 threads). They cover the protocols as written, not arbitrary thread counts.

## Unsafe, FFI and tools

- Miri covers only the paths the tests run. It used nightly 2026-12-11 (rustc 1.102.0-nightly);
  the root workspace never needs nightly.
- AddressSanitizer could not run on this machine (Rust nightly's ASan runtime and Apple clang 21's
  ASan don't link together). FFI memory safety was checked with `leaks` (0 leaks) and code review.
- Profilers (samply, perf, Instruments) and PGO are documented but were not run.
- The false-sharing result that 64-byte padding was enough on a CPU reporting 128-byte lines was
  not investigated further.

## Templates

- embedded-template is build-verified only (no hardware, no QEMU). Its memory map is for STM32F411.
- desktop-template was only launched, not interacted with; it needs Rust ≥ 1.95 (eframe 0.38) while the
  root workspace declares 1.89.
- microservice-template: the forced-abort path after the shutdown grace period is implemented but not
  exercised by a test (no slow route).
- Templates are verified on macOS only; the Linux CI job has not run.

## Dependencies

- `cargo deny` warns about duplicate versions of `windows-sys` / `windows-link` (transitive, from
  the Tokio and Criterion trees). The policy allows duplicates as warnings.

## Rendering

- In the HTML book, links from `docs/` to files outside it (crate sources, `TASKS.md`,
  `resources/`) don't resolve, because mdBook only serves `docs/`. They work when browsing the
  repository on GitHub or locally. Possible fix: set `git-repository-url` and rewrite links with
  a preprocessor.
- On GitHub, `{{#include}}` directives appear verbatim. Each one has a source link beside it.

## Example application limitations

- `todo-cli`: no file locking (concurrent runs can lose updates), no parent-directory fsync after
  rename, and the whole file is rewritten on each command. Details in its README.

## Production applications

- `applications/rest-api` is a demonstration of production practices, verified by tests, a load run and a Docker
  deployment on one machine; it has not run under real traffic. Its own LIMITATIONS.md lists the gaps
  (no email verification or password reset, per-instance rate limits, TLS terminated in front).
- `applications/job-queue` delivers **at least once**: jobs interrupted by a crash run again (measured: 8 of 200 after
  a SIGKILL). No transactional completion API yet; see its LIMITATIONS.md.
- `applications/dataproc`: a single CSV tokenizer caps CSV throughput (~15 M records/s measured); CSV
  `max_record_bytes` is checked after buffering; float aggregates are not bit-reproducible across worker
  counts; no spill to disk. See its LIMITATIONS.md.
- `compile_fail` error codes (`compile_fail,E0382`) are enforced only by nightly rustdoc; the stable
  CI doc jobs check only that such snippets fail to compile. They were checked on nightly on 2026-12-13.
- Standalone workspaces are not covered by the root `cargo test`; run `scripts/verify-production.sh` (needs Docker).

## Environment

- The Rust toolchain was installed through Homebrew's keg-only `rustup`, which is **not on `PATH`
  by default**. Use `export PATH=/opt/homebrew/opt/rustup/bin:$PATH` (see CLAUDE.md).
