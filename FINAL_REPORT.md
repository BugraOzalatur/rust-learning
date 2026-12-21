# Final Report: Rust Engineering Handbook

Date: 2026-12-13. Machine: Apple M5 (10 cores), macOS 26, rustc 1.100.1 stable (MSRV checks with
1.89; Miri and nightly doctests with the nightly toolchain recorded in VERIFICATION.md).

This report summarizes what the repository contains, how each part was verified, and, just as
importantly, what was **not** verified. Detailed command logs are in [VERIFICATION.md](VERIFICATION.md);
per-task status is in [TASKS.md](TASKS.md).

## What exists

| Area | Content |
|---|---|
| Handbook | 48 Markdown pages covering chapters 00–36, rendered by mdBook; 129 code includes pulled from compiled, tested files via anchors |
| Root workspace | 48 crates: examples, patterns, experiments, benchmarks, `crates/error-handling`, `crates/telemetry`, 24 non-production applications and dataproc |
| Applications | 8 beginner, 8 intermediate, 8 advanced, 3 production-oriented (rest-api, job-queue, dataproc), each production app with 10 operational documents |
| Templates | 9 standalone project templates (library, CLI, workspace, API, microservice, clean architecture, WASM, embedded, desktop) |
| Measurements | Criterion benchmarks, allocation counts, memory layouts, binary sizes, load tests of the production apps, a profile-driven optimization in dataproc |
| Process | AGENTS.md rules for AI agents, 28 architectural decision records, CI workflow, tracking files |

Task status: 53 VERIFIED, 1 DEFERRED (T-012, CI workflow: kept but never run on a remote; out of scope by the maintainer's decision, every command run locally), 1 DROPPED
(T-094, fuzz targets: run once, then removed at the maintainer's request), and T-100 (this review).

## Final verification run (2026-12-13)

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | OK |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | OK |
| `cargo test --workspace --locked` | **436 passed, 0 failed, 1 ignored** |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK |
| `cargo deny check` | advisories, bans, licenses, sources OK |
| `cargo +1.89 check --workspace --all-targets --locked` (MSRV) | OK |
| Loom: `RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release` | 3 passed (incl. detection of the seeded `Relaxed` bug) |
| Miri: `cargo +nightly miri test -p unsafe-rust` | 12 + 1 passed; no undefined behaviour reported |
| `scripts/verify-templates.sh` | all 9 templates OK (fmt, clippy, tests, target builds) |
| `scripts/verify-production.sh` (rest-api, job-queue: fmt, clippy, tests against PostgreSQL in Docker, docs, deny, image build) | OK: rest-api 8 unit + 8 integration, job-queue 9 unit + 13 integration (PostgreSQL 17 in Docker); deny OK; both images built |
| `mdbook build book`, `mdbook test book` (stable and nightly) | OK |
| `python3 scripts/check-book-links.py` | 1119 internal links in 50 rendered pages OK |

## Bugs found by verification (each fixed with a regression test)

| Where | Bug | Found by |
|---|---|---|
| rest-api | Oversized bodies returned 400 instead of 413 | Integration test of the body limit |
| job-queue | Fencing by worker id let a worker's stale claim overwrite its own newer claim | Reasoning about lease expiry; regression test `lease_tokens_fence_claims_of_the_same_worker` |
| job-queue | After the fencing fix, heartbeats sent job ids where lease ids were expected: every lease looked lost | Integration tests + temporary debug log |
| dataproc | An NDJSON line without a newline was buffered without limit | Security review while writing SECURITY.md |
| Documentation | Several claims in drafts didn't match the code (e.g. which database a test uses, which retries a proxy makes, stable rustdoc enforcing `compile_fail` error codes) | Checking every claim against the code or a probe before publishing; corrections are listed in VERIFICATION.md |

## Not verified (read before relying on the repository)

- **CI has never run on GitHub.** The workflow is written and parsed; every command in it was run locally.
- **Single machine.** All measurements are from one Apple M5 Mac. Linux and Windows test jobs exist
  in CI but haven't run. Numbers will differ on other hardware.
- **Production apps** are demonstrations of production practices, not services that have run in
  production. Load tests and failure drills (SIGKILL, graceful stop) were local.
- **Embedded firmware** was built, not run on hardware. **Desktop** template: window launched on
  macOS only. **WASM**: called from Node, not tested in browsers.
- **Domain frameworks** listed for orientation (Bevy, Tauri, candle, burn, ort, Polars, DataFusion,
  Leptos, …) were not built here; their chapters say so per crate.
- **Fuzzing** was a one-off 60-second run per target, no longer reproducible from the repository.
- **`compile_fail` error codes** are only enforced on nightly rustdoc; stable CI checks only that
  such snippets fail.
- **Cross-compilation** beyond `thumbv7em-none-eabihf` and `wasm32-unknown-unknown` (musl, amd64
  images, `cross`, `cargo-zigbuild`) is described but not verified.

Full list: [KNOWN_LIMITATIONS.md](KNOWN_LIMITATIONS.md).

## Suggested next steps

1. Push to a remote and let CI run on Linux, macOS and Windows; fix what differs.
2. Re-add fuzz targets in an isolated `fuzz/` workspace with a scheduled CI job, if continuous
   fuzzing is wanted.
3. Evaluate sqlx 0.9 (released after the production apps were written); if it no longer conflicts
   with rusqlite through `links`, the production apps could rejoin the root workspace (D-026).
4. Add a nightly doctest job so `compile_fail` error codes are enforced continuously.
5. Re-measure the benchmarks on Linux server hardware.
