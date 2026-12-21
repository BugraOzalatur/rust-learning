# AGENTS.md: Rules for AI Coding Agents (and Humans)

These rules apply to any AI assistant or contributor changing this
repository. They also work as a general guideline for AI-assisted Rust
development elsewhere.

## Repository facts (verify, don't assume)

- Toolchain: **stable** (`rust-toolchain.toml`); edition **2024**;
  declared `rust-version` 1.89. The version actually validated is in
  `VERIFICATION.md`.
- Root workspace: host-portable stable crates only. Embedded, WASM, nightly
  and platform-specific projects get **isolated workspaces** (DECISIONS.md D-003).
- Lints: `[workspace.lints]` in the root `Cargo.toml`. `unsafe_code` is
  `deny`; `clippy::unwrap_used` warns outside tests; CI uses `-D warnings`.
- Docs: `docs/` is the mdBook source (`book/book.toml`). Code shown in docs
  is included from tested crates via `ANCHOR` comments. Never paste code
  into docs that isn't compiled somewhere.
- Tracking: `TASKS.md` (status), `PROGRESS.md` (log), `COVERAGE_MATRIX.md`,
  `DECISIONS.md`, `VERIFICATION.md`, `KNOWN_LIMITATIONS.md`.

## Quality gate (run before claiming done)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # includes doctests and compile_fail checks
cargo doc --workspace --no-deps
mdbook build book && mdbook test book && python3 scripts/check-book-links.py   # if docs changed
scripts/verify-templates.sh       # if templates changed
scripts/verify-production.sh      # if applications/rest-api or job-queue (standalone, need Docker) changed
cargo deny check                  # if dependencies changed
RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release   # if atomics changed
cargo bench -p benchmarks         # only to (re)measure; record results with environment
```

Record what you ran and the result in `VERIFICATION.md`. **Never write
"tests pass" for a command you did not run.** If a tool is unavailable,
say so.

## Principles

### Correctness and honesty
1. Use stable Rust by default. Nightly-only features go in isolated, labelled projects.
2. Check the edition and toolchain before using newer syntax (for example, edition 2024 requires `#[unsafe(no_mangle)]`).
3. **Don't invent crate APIs.** Check docs.rs or the crate source, or compile a probe. Don't invent versions; use `cargo info <crate>` or `cargo add`.
4. Don't claim a benchmark improvement without a measurement that states hardware, toolchain, profile and method. Report results that contradict expectations too (see `docs/10-performance/benchmarks.md`).
5. Don't fabricate references, RFC numbers or compiler guarantees. Label claims as *guarantee*, *implementation detail*, *nightly* or *recommendation*.

### Safety
6. Prefer safe Rust. `unsafe` needs a justification, a `// SAFETY:` comment per block, a documented `# Safety` section on `unsafe fn`, tests, and a Miri run where supported.
7. Never store secrets in source, tests or examples. Use `Redacted<T>` (or `secrecy`) for secrets held in memory.
8. Don't log sensitive data. Public error messages must not leak internals (see `crates/error-handling`).

### Design
9. Inspect the existing code before changing it. Follow local conventions.
10. Consider ownership before smart pointers: borrow → own/move → `Box` → `Rc`/`Arc` → interior mutability.
11. Avoid unnecessary `.clone()`. Each clone in a hot path must be deliberate.
12. Make invalid states unrepresentable where it's practical (newtypes, enums, type-state). Don't over-model.
13. Keep modules cohesive and public APIs minimal (`pub(crate)` by default for internals).
14. Don't introduce a trait or generic without a second implementation or a concrete need (tests alone rarely justify a trait; prefer fakes or real implementations).
15. Avoid unnecessary dependencies. Apply the checklist in `resources/crate-selection-guide.md`.
16. Use explicit error handling: `Result` with typed errors in libraries; no `unwrap()` on input, I/O or network.
17. Never silently ignore errors. `let _ = fallible();` needs a comment saying why.

### Concurrency
18. Use bounded concurrency and bounded queues. Every queue has a capacity, and every spawn loop has a limit.
19. Never block an async runtime thread (no `std::thread::sleep`, blocking I/O or heavy CPU work in async tasks; use `spawn_blocking` or a separate pool).
20. Don't hold a `std::sync::Mutex` guard across `.await`.
21. Every network call has a timeout. Retries have a budget, backoff and jitter, and apply only to idempotent operations.
22. Futures used in `select!` or under `timeout` must be cancel-safe: keep partial progress in state that outlives the future (see `examples/async-patterns/src/cancellation.rs`).
23. Time-dependent async tests use Tokio's paused clock (`start_paused = true`) instead of real sleeps.

### Process
24. Add a regression test for every bug fix.
25. Preserve public API contracts unless a change is explicitly authorized.
26. Don't modify unrelated files.
27. Don't suppress compiler or Clippy warnings without a justification comment at the `#[allow]` / `#[expect]` site (prefer `#[expect]`, which warns once the lint no longer fires).
28. Document architectural decisions in `DECISIONS.md`.

## Standard workflow

```text
Understand requirements → Inspect existing code → Identify constraints
→ Design solution → Review ownership model → Review error model
→ Review concurrency model → Implement → cargo fmt → cargo check
→ cargo clippy -D warnings → cargo test → Security review
→ Performance review (only if relevant; measure) → Update docs and tracking
→ Final verification (record in VERIFICATION.md)
```

## Common AI-generated Rust mistakes

| Mistake | Why it's wrong | Do instead |
|---|---|---|
| Sprinkling `.clone()` until it compiles | Hides design problems; costs allocations | Restructure borrows; see docs/05 "Alternative designs" |
| `Arc<Mutex<T>>` for read-only data | Pointless locking | `Arc<T>` |
| `fn f(s: &String)`, `fn f(v: &Vec<T>)` | Over-restrictive | `&str`, `&[T]` |
| `unwrap()` on parse or I/O | Crash = denial of service | `?` with a typed error |
| Invented methods (`Vec::remove_item`, `str::substring`) | Don't exist | Check docs.rs; compile |
| Outdated APIs (`lazy_static!` where `LazyLock` suffices, `#[no_mangle]` in edition 2024) | Edition and std drift | Check the edition guide |
| `tokio::spawn` in an unbounded loop | Memory blow-up, no backpressure | `Semaphore`, `JoinSet` with a limit, bounded channel |
| `std::thread::sleep` in async | Blocks a runtime worker | `tokio::time::sleep` |
| `Result<T, String>` | Unmatchable, no source chain | `thiserror` enum |
| Asserting `repr(Rust)` sizes in tests | Not guaranteed | Assert only documented guarantees (see `experiments/memory-layout`) |
| `as` for narrowing | Silent truncation | `try_from` |
| Unnecessary `Box<dyn Trait>` with a single impl | Indirection without benefit | A concrete type or a generic |
| Traits introduced only for mocking | Complexity | Fakes, in-memory adapters, real dependencies in tests |

## Example: good AI-generated code

```rust
/// Parses `key=value` lines, skipping blanks and `#` comments.
/// Borrows from the input: no allocation per entry.
fn parse_env(input: &str) -> Result<Vec<(&str, &str)>, String> {
    input
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .enumerate()
        .map(|(i, line)| {
            line.split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .ok_or_else(|| format!("line {}: expected key=value", i + 1))
        })
        .collect()
}

assert_eq!(parse_env("# c\nA=1\n\nB = two").unwrap(), [("A", "1"), ("B", "two")]);
assert!(parse_env("oops").is_err());
```

(The `String` error type is acceptable in a one-off helper like this
example. In a library, use a typed error. Note also that the reported line
number counts filtered lines only, a deliberate simplification.)
