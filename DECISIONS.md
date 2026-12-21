# Architectural Decision Log

Format: context → decision → consequences. Newest last.

## D-001: Single root Cargo workspace, edition 2024, resolver 3 (2026-12-12)
**Context.** Many crates (examples, patterns, apps, shared libs) need consistent lints, versions
and one lockfile.
**Decision.** One root workspace with `[workspace.package]`, `[workspace.dependencies]` and
`[workspace.lints]`. Edition 2024, `resolver = "3"` (MSRV-aware dependency resolution).
**Consequences.** `cargo test --workspace` validates everything at once. Adding a crate means
adding it to `members`.

## D-002: Repository root = handbook root (2026-12-12)
**Context.** The task's tree shows a `rust-engineering-handbook/` folder; the existing project
directory is `rust-learning/` (an empty IntelliJ project).
**Decision.** Use the existing directory as the repository root rather than nesting a subfolder.
The existing `.idea/` and `rust-learning.iml` files are left untouched (and git-ignored).
**Consequences.** Paths in docs are relative to this root.

## D-003: Isolated workspaces for incompatible targets (2026-12-12)
**Context.** Embedded (`no_std`, thumbv7em), WASM (`wasm32-unknown-unknown`), nightly experiments
and OS-specific apps can't build with `cargo test --workspace` on a stock host toolchain.
**Decision.** Those projects will each have their own `Cargo.toml` `[workspace]` (excluded from the
root) and their own CI job. The root workspace stays stable and host-portable.
**Consequences.** Contributors run their gates separately; documented per project.

## D-004: mdBook renders `docs/` directly (2026-12-12)
**Context.** The task's tree shows both `docs/` and `book/src/`. Two copies would drift apart.
**Decision.** `book/book.toml` sets `src = "../docs"`; `docs/SUMMARY.md` is the book's table of
contents. `book/src/` is not used.
**Consequences.** A single source of truth. Links from docs to files outside `docs/` (crate
sources, `TASKS.md`) work on GitHub but not in the rendered HTML book (see KNOWN_LIMITATIONS).

## D-005: Code in docs is included from tested crates (2026-12-12)
**Context.** Requirement: docs must not drift from executable code.
**Decision.** Examples live in crates with `// ANCHOR:` markers; docs use mdBook
`{{#include path:anchor}}` in `rust,ignore` fences (the code is tested by `cargo test` in its
crate, not by `mdbook test`). Inline snippets in docs must be std-only and compile; `mdbook test`
verifies them. Invalid code is a `compile_fail` doctest; the doc shows the captured compiler output.
**Consequences.** On GitHub, include directives appear raw, so every include has a source link next to it.

## D-006: Dependency versions resolved, never guessed (2026-12-12)
**Decision.** Versions in `[workspace.dependencies]` come from `cargo info` / the crates.io API at
the time they are added, with the date recorded. Minimal feature sets.

## D-007: `rust-version = 1.88` declared; verified only on the toolchain in VERIFICATION.md (2026-12-12)
**Context.** proptest 1.12 needs 1.88; edition 2024 needs ≥ 1.85.
**Decision.** Declare 1.88. CI has an MSRV job, but it has not been run yet (no remote).
**Consequences.** The MSRV claim stays unverified until CI runs (KNOWN_LIMITATIONS).

## D-008: Compile-fail tests use rustdoc `compile_fail`, not trybuild (2026-12-12)
**Context.** `trybuild` compares exact stderr, which changes between compiler versions and makes
the suite brittle.
**Decision.** Use `compile_fail` doctests next to the explanation. Docs show captured error text
labelled with the compiler version.
**Consequences.** On stable, rustdoc does not verify the error *code*, only that compilation fails.
Mitigation: keep each compile_fail snippet minimal so it can fail for only one reason.

## D-009: Layout tests assert only documented guarantees (2026-12-12)
**Decision.** `experiments/memory-layout` asserts `repr(C)` offsets, niche guarantees for
`Option<&T>`/`Box`/`NonZero`/`NonNull`, and primitive sizes. Everything else (`String` size,
`repr(Rust)` reordering, wide-pointer size) is printed and labelled "impl-detail", never asserted.

## D-010: Shared error crate with public/internal message split (2026-12-12)
**Decision.** `crates/error-handling` provides `ErrorKind` (HTTP status, sysexits code,
retryability), `AppError` (`Display` = public message only; cause via `source()`; `Internal` never
exposes text), `ResultExt`, chain rendering and `Redacted<T>`. Libraries keep their own thiserror
enums; `AppError` is for application boundaries.

## D-011: License MIT (2026-12-12)
**Decision.** MIT for simplicity; no user preference was given. `deny.toml` allows the common
permissive licences of the ecosystem (some are pre-provisioned for later phases, hence the
"license not encountered" warnings).

## D-012: Rust toolchain installed via Homebrew `rustup` (2026-12-12)
**Context.** The machine had no Rust toolchain; validation is mandatory.
**Decision.** `brew install rustup` (keg-only), then `rustup default stable`, which gave
1.100.1. Also installed `mdbook`, `cargo-deny` and `cargo-audit` via Homebrew. The user's shell
profile was not modified. Reversible with `brew uninstall rustup mdbook cargo-deny cargo-audit`.

## D-013: Loom via `cfg(loom)` with check-cfg in workspace lints (2026-12-13)
**Context.** Loom replaces std atomics and threads at compile time. A crate can't combine
`[lints] workspace = true` with its own lint keys.
**Decision.** Declare `unexpected_cfgs = { check-cfg = ["cfg(loom)"] }` once in `[workspace.lints.rust]`.
Loom-checkable modules swap imports with `#[cfg(loom)]`. Loom tests live in a `#![cfg(loom)]`
integration test, built into a separate target directory (`CARGO_TARGET_DIR=target/loom`)
so they don't invalidate the normal build cache.

## D-014: Minimal hand-written HTTP client instead of reqwest for the async examples (2026-12-13)
**Context.** The task asks for concurrent HTTP request examples. reqwest plus rustls roughly
doubles the dependency tree and compile time, and real network tests would be nondeterministic.
**Decision.** `examples/async-patterns/src/http.rs` implements just enough HTTP/1.1 GET for the
patterns (timeout, size limit, injection-safe path, bounded concurrency), and is tested against an
in-process server. The docs state clearly that production code should use reqwest. A reqwest
example belongs in the production REST API application (T-074).

## D-015: Deterministic time in async tests (2026-12-13)
**Decision.** Time-dependent async tests use `#[tokio::test(start_paused = true)]`
(`tokio/test-util`, dev-only). Tests that need real sockets or threads use generous upper bounds
and were run 15 times in a row without failure before being accepted.

## D-016: Benchmark recording policy (2026-12-13)
**Decision.** Benchmarks run with warm-up 1 s, measurement 3 s and 50 samples. Results are
recorded verbatim (Criterion's lower/estimate/upper bounds) with the full environment, including
results that contradict common advice. Surprising results are investigated (e.g. assembly
inspection for AoS/SoA) before they are explained. CI only compiles the benches.

## D-017: std-only async internals without `unsafe` (2026-12-13)
**Decision.** The educational executor uses `std::task::Wake` (no `RawWakerVTable`) and
`Box::pin` instead of unsafe pin projection. `Join` implements `Unpin` manually; the soundness
argument is documented at the impl.

## D-018: Per-module unsafe opt-out; Miri on nightly in CI only (2026-12-13)
**Decision.** `unsafe_code` stays `deny` workspace-wide. Modules that need unsafe add
`#[allow(unsafe_code)]` with a comment, so `grep -rn "allow(unsafe_code)"` lists the whole unsafe
surface. The root workspace stays on stable. Miri runs as `cargo +nightly miri test -p unsafe-rust`
(locally and in a separate CI job); nightly is never required to build.

## D-019: syn 3 with minimal features; compile_fail doctests instead of trybuild (2026-12-13)
**Context.** syn 3.0.10 was already in the lockfile through serde_derive and clap_derive.
**Decision.** The derive uses syn 3 (`derive`, `parsing`, `printing`, `proc-macro` only), adding
no new syn version. Macro error cases are tested with `compile_fail` doctests (D-008), each checked
by hand once to fail with the intended message. trybuild would pin exact compiler output, which
changes between rustc versions.

## D-020: Vendored C compiled with `cc`; no bindgen (2026-12-13)
**Decision.** The FFI example uses a small vendored C file and hand-written declarations, so the
build needs only a C compiler (not libclang). bindgen and cbindgen are documented and recommended
for real, larger APIs.

## D-021: Templates are standalone workspaces verified by a script (2026-12-13)
**Context.** Templates are meant to be copied out of the repository. As root members they would
inherit `workspace = true` keys and the root lockfile, and break once copied.
**Decision.** Each template has its own `[workspace]` table, `Cargo.lock`, lint table (copied from
`templates/_shared/`) and CI file. `scripts/verify-templates.sh` checks all of them (fmt, clippy,
tests with `--locked`, plus wasm32/thumbv7em builds) with one shared `CARGO_TARGET_DIR`, and a CI job
runs it. The desktop template declares `rust-version = "1.95"` because eframe 0.38 requires it;
the root workspace's MSRV (1.88 at the time, now 1.89 per D-023) is unaffected.

## D-022: Microservice image: distroless `cc` runtime, healthcheck built into the binary (2026-12-13)
**Decision.** Builder `rust:1-slim-bookworm`; runtime `gcr.io/distroless/cc-debian12:nonroot`
(glibc and CA certificates, no shell or package manager, non-root by default). Because there is no
shell or curl, `HEALTHCHECK` runs `my-service healthcheck`, a subcommand that probes `/health` with
a timeout. Considered: `scratch` + musl (smaller, but musl's allocator is slower and it needs
target setup) and debian-slim (bigger, has a shell). Measured image: 13.5 MB.

## D-023: Raise the workspace MSRV to 1.89 for a patched SQLite (2026-12-13)
**Context.** `cargo deny` reported RUSTSEC-2026-0459 (CVE-2026-119375): SQLite before 3.54.0 can return
uninitialized page-cache memory when opening a database together with a crafted `-wal` file. The
MSRV-aware resolver had chosen rusqlite 0.40.2 (libsqlite3-sys 0.38.2, affected) because every patched
rusqlite (≥ 0.41) declares Rust 1.89.
**Decision.** Raise `workspace.package.rust-version` from 1.88 to 1.89 and use rusqlite 0.44.0. The validated
toolchain (1.100.1) is far above either. Rejected: ignoring the advisory in `deny.toml` (the bookmarks app
opens user-chosen files, the exposed case); a per-crate MSRV (the CI MSRV job checks the whole workspace);
linking system SQLite (exposure then depends on the host's version, and builds stop being reproducible).
Templates keep their own MSRVs; they don't use SQLite.

## D-024: HTTP client: reqwest 0.13 with rustls (aws-lc-rs) (2026-12-13)
**Decision.** The HTTP-client applications use reqwest 0.13.5 with `default-features = false` and
`rustls, http2, json, stream`: pure-Rust TLS, no system OpenSSL, the same behaviour on every OS.
The rustls default crypto provider is aws-lc-rs; its license expression is satisfiable with the
allow-list. `webpki-root-certs` (Mozilla root certificates, CDLA-Permissive-2.0, a data license)
gets a **crate-scoped** `deny.toml` exception rather than a global allowance.
**Alternatives.** `native-tls` (system TLS; OpenSSL on Linux), `ureq` (blocking; fine for simple CLIs),
hyper directly (more code).

## D-025: Advanced apps reuse crates already in the tree (2026-12-13)
**Decision.** Two direct dependencies were added for the advanced applications, both already
compiled for other members, so neither adds a new crate to the build:
- `http-body-util` 0.1.5 (reverse-proxy): only to recognise `LengthLimitError` when a request body
  exceeds the limit (413 instead of 400), following the pattern documented in axum's `to_bytes`.
- `aws-lc-rs` 1.20.0 (notifier): HMAC-SHA256 webhook signatures. It is the rustls crypto provider
  that reqwest already builds, and its `hmac` API is ring-compatible. `ring` was considered first;
  `cargo tree -i ring` showed nothing compiled it, so using it would have added a second crypto stack.
**Rule kept.** No hand-written cryptography: the notifier only formats the tag as hex and checks it
with the library's constant-time `verify`; an RFC 4231 test vector guards the integration.
**Alternatives.** RustCrypto `hmac` + `sha2` (pure Rust, two new crates).

## D-026: Production applications are standalone workspaces (2026-12-13)
**Context.** Adding sqlx 0.8 to the root workspace failed to resolve: sqlx declares an *optional*
`libsqlite3-sys` 0.30, rusqlite (bookmarks) needs `libsqlite3-sys` 0.41 for RUSTSEC-2026-0459, and
Cargo checks `links` conflicts across optional dependencies, so one lockfile can't hold both.
**Decision.** Production applications (`applications/rest-api`, and later B and C where useful) are
standalone workspaces with their own `Cargo.lock`, `deny.toml`, lint table (copied from the root) and
MSRV 1.89, verified by `scripts/verify-production.sh` and a `production` CI job (Docker on the runner).
sqlx stays on 0.8.6 because 0.9 needs Rust 1.94.
**Alternatives.** Downgrade rusqlite (reopens the advisory); replace sqlx with tokio-postgres plus a
hand-written migration runner (more code, less representative); raise the workspace MSRV (doesn't
fix the `links` conflict).
**Consequence.** The root `cargo test --workspace` does not cover these apps; the gate in AGENTS.md
lists the extra script.

## D-027: Job system on PostgreSQL with leases fenced by per-claim tokens (2026-12-13)
**Context.** Production application B needs persistence, multiple workers, crash recovery and
honest delivery semantics without adding a broker to the handbook's infrastructure.
**Decision.** PostgreSQL `FOR UPDATE SKIP LOCKED` claims; ownership as a renewable lease; every
claim gets a fresh `lease_id` that heartbeats and result writes must present; a reaper in every
worker requeues expired leases; at-least-once delivery documented case by case.
**Why tokens, not worker ids.** The worker-id version was tested first and had two holes: a stale
attempt could write over a later claim by the same worker, and an orphaned claim was renewed
forever. Regression test `lease_tokens_fence_claims_of_the_same_worker`.
**Alternatives.** Holding a row lock for the job's duration (a connection per running job, work
lost on any blip); Redis/Kafka (more infrastructure, other trade-offs); advisory locks (session-
scoped, so they don't survive connection pools well).

## D-028: Data engine on std threads with an order-preserving token window (2026-12-13)
**Context.** Production application C needs streaming, parallelism, bounded memory, backpressure and
deterministic output.
**Decision.** One reader thread (CSV tokenizing must be sequential because of quoted newlines),
N workers, and the calling thread as an ordered writer, connected by bounded `sync_channel`s. A
counting window of `max_in_flight` tokens is held by each batch from read to write, which bounds the
reorder buffer too (a bounded channel alone does not). Strict typing with a reject budget; atomic
output; compensated float summation.
**Alternatives.** Async (no I/O concurrency to exploit); rayon `par_bridge` (unordered, unbounded
collect); parallel CSV chunking (complex; the measured single-tokenizer ceiling was acceptable and is
documented).
