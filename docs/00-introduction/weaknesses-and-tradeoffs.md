# Weaknesses, Trade-offs and When Not to Use Rust

## Overview

Every strength in [the previous chapter](strengths.md) has a cost. This
chapter is deliberately as detailed as the strengths chapter: choosing
Rust for the wrong project is an expensive mistake.

## Learning curve, ownership and lifetimes

Ownership, borrowing and lifetimes have no direct equivalent in most
mainstream languages. Designs that are routine elsewhere, such as graphs
with back-pointers, observer lists holding mutable references, or caches
returning references into themselves, run into the borrow checker and need
a different shape: indices instead of pointers, `Rc`/`Weak`, arenas, or
message passing.

**Mitigation.** Start with owned data and `clone()` in non-hot paths, then
optimize. Learn the four or five standard workarounds (see
[Ownership](../05-ownership-borrowing/README.md#alternative-designs-when-the-borrow-checker-says-no)).
Expect a few weeks before a developer experienced in another language is
productive, and months before they are fluent in idiomatic Rust.

## Self-referential structures

A struct cannot safely hold a reference into its own field, because moving
the struct would invalidate the reference. Async futures need exactly
this, which is why `Pin` exists. Workarounds are to store indices or
offsets, split the owner and the borrower into two values, or use crates
such as `ouroboros` or `self_cell` (which contain audited `unsafe`).

## Compile times

Monomorphization, LLVM optimization and whole-crate compilation units make
clean builds slow compared with Go or Java. Incremental debug builds are
usually acceptable; clean release builds of large services can take
minutes.

**Mitigation.** Split workspaces into crates that can compile in parallel,
use `cargo check` in the editor loop, avoid heavy proc-macro dependencies,
consider a faster linker (on `x86_64-unknown-linux-gnu`, stable Rust
already uses `rust-lld` by default), cache CI builds, and measure with
`cargo build --timings`.

## Binary size

The defaults favour speed and debuggability: static linking of Rust
dependencies, monomorphized copies, and panic and formatting machinery. A
"hello world" release binary is a few hundred KiB. The `release-small`
profile in this repository's root `Cargo.toml` shows the usual levers
(`opt-level = "z"`, LTO, `codegen-units = 1`, `panic = "abort"`, `strip`).
Measure with `cargo bloat` (third party) before tuning.

## Dependency complexity and supply chain

`std` is intentionally small. HTTP, async runtimes, serialization,
regex, random numbers and time zones all come from crates, so real projects
pull in dozens to hundreds of transitive dependencies.

**Mitigation.** `cargo tree`, `cargo deny` (licences, advisories,
duplicates; configured in [`deny.toml`](../../deny.toml)), `cargo audit`,
`cargo vet`, and a policy for adding dependencies (see `AGENTS.md`).

## Async complexity

- **No built-in runtime.** You choose one (Tokio dominates), and libraries
  often tie you to it.
- **Coloured functions.** `async` and blocking code mix awkwardly.
  Blocking inside an async task stalls the whole worker thread.
- **Cancellation by drop.** Any `.await` point can be the last one if the
  future is dropped, so code must be *cancellation-safe*.
- **`Send` bounds and `Pin`.** These produce confusing errors, for example
  holding a `std::sync::MutexGuard` across `.await` makes the future
  `!Send`.
- **Async traits.** Native `async fn` in traits has been stable since Rust
  1.75, but those traits are not dyn-compatible, so `dyn` use still needs
  boxing (manually or with the `async-trait` crate).

If you only need a few concurrent operations, threads are simpler. See the
"async or threads" decision guide in `docs/09-async-programming`.

## Dynamic programming limitations

There is no runtime reflection, no monkey-patching, no `eval` and no
inheritance. Plugin systems need dynamic libraries over a C ABI, WASM, or
an embedded scripting language. Serialization relies on derive macros
instead of reflection.

## GUI ecosystem maturity

Rust has several active GUI projects (Tauri for webview-based apps, and
egui, Iced, Slint and Dioxus), but no toolkit with the maturity,
accessibility coverage and designer tooling of Qt, SwiftUI, WinUI or the
web platform. For a conventional business desktop app, Tauri (a Rust
backend with a web UI) is often the pragmatic choice.

## Machine learning ecosystem maturity

Training happens overwhelmingly in Python (PyTorch, JAX). Rust is
strong in **inference and data tooling** (Candle, Burn, ONNX Runtime
bindings, `tokenizers`, Polars), and as the native core behind Python
packages (PyO3 and maturin). Pure-Rust training for research is a niche
choice.

## Hiring, maintenance and development speed

The Rust talent pool is smaller than the pools for Java, Python,
TypeScript or Go. For throwaway prototypes, data exploration or CRUD
applications with simple requirements, the up-front design rigour slows
iteration. Rust code is typically cheap to *maintain and refactor* once
written, because the compiler catches many regressions. That is a real
benefit, but it pays off over a long-lived codebase, not a two-week
experiment.

## Compile-time versus runtime trade-offs

Rust moves cost to compile time: generics are monomorphized, checks are
static, and code is generated by macros. You pay with build time and
sometimes with code size. Choosing `dyn Trait` instead of generics trades a
small runtime cost for faster builds and smaller binaries, and is often
the right call outside hot paths.

## Unsafe Rust risks

`unsafe` code that violates an invariant causes **undefined behaviour**,
which can surface far from the bug. Rust's aliasing model is still being
formalized: Stacked Borrows and Tree Borrows are experimental models
checked by Miri, not normative specifications. Writing sound `unsafe` code
is harder than writing C, because safe callers are allowed to rely on its
guarantees.

## Platform-specific limitations

Tier 2 and Tier 3 targets have weaker guarantees. Some platforms
(certain RTOSes, consoles, mainframes) need vendor toolchains. Windows
builds need the MSVC build tools or the GNU toolchain. iOS and Android
need their platform SDKs.

---

## When Rust Should Not Be Selected

Choose something else when **most** of these hold:

- The project is a short-lived prototype, a script or an exploratory notebook.
- The bottleneck is developer time, not CPU, memory or reliability.
- The team has no Rust experience and the deadline leaves no room to learn.
- The domain's best ecosystem is elsewhere: ML training (Python), native
  mobile UI (Swift or Kotlin), enterprise integration (JVM or .NET), or
  rich browser frontends (TypeScript).
- A GC language's latency profile is fine and its productivity is higher
  for this team.
- Heavy runtime dynamism is central: plugins written by end users, or
  reflection-driven frameworks.

## Technology Decision Matrix

Ratings are **relative, qualitative judgments** for typical use, written by
this handbook's authors to support a decision. They are not benchmark
results. "●●●" means strongest among the languages listed.

| Criterion | Rust | C | C++ | Go | Python | Java | C# | TypeScript | Zig |
|---|---|---|---|---|---|---|---|---|---|
| Memory safety by default | ●●● | ○ | ●○○ | ●●● | ●●● | ●●● | ●●● | ●●● | ●○○ |
| Data-race safety | ●●● (compile time) | ○ | ○ | ●○○ (race detector at runtime) | ●●○ (GIL; free-threaded builds are new) | ●○○ | ●○○ | ●●○ (single-threaded event loop) | ○ |
| Peak CPU performance | ●●● | ●●● | ●●● | ●●○ | ●○○ | ●●○ | ●●○ | ●○○ | ●●● |
| Latency predictability (no GC) | ●●● | ●●● | ●●● | ●●○ | ●○○ | ●●○ (modern GCs) | ●●○ | ●○○ | ●●● |
| Development speed (typical team) | ●○○→●●○ with experience | ●○○ | ●○○ | ●●● | ●●● | ●●○ | ●●○ | ●●● | ●○○ |
| Compile/build speed | ●○○ | ●●● | ●○○ | ●●● | n/a | ●●○ | ●●○ | ●●○ | ●●○ |
| Ecosystem breadth | ●●○ | ●●○ | ●●● | ●●○ | ●●● | ●●● | ●●● | ●●● | ●○○ |
| Long-term maintenance cost | ●●● | ●○○ | ●○○ | ●●● | ●○○ (dynamic typing) | ●●○ | ●●○ | ●●○ | ●●○ |
| Deployment simplicity | ●●● (single binary) | ●●○ | ●●○ | ●●● (single binary) | ●○○ | ●●○ (JVM) | ●●○ | ●●○ (Node) | ●●● |
| C interop | ●●○ | ●●● | ●●● | ●○○ (cgo cost) | ●●○ | ●○○ (JNI/FFM) | ●●○ (P/Invoke) | ●○○ | ●●● |
| Embedded / bare metal | ●●○ | ●●● | ●●○ | ○ (TinyGo) | ○ (MicroPython) | ○ | ○ | ○ | ●●○ |

### By workload

| Workload | Strong defaults | Rust is a good fit when… |
|---|---|---|
| CRUD web backend | Go, Java/Kotlin, C#, TypeScript | latency or resource cost matters, or the team already knows Rust |
| High-throughput proxy / network infrastructure | Rust, Go, C++ | tail latency and memory efficiency matter |
| CLI tools | Go, Rust | fast startup, single binary, rich parsing |
| Data pipelines | Python (orchestration), JVM (Spark) | you write the engine, or the hot transforms (Polars, DataFusion) |
| ML training | Python | rarely |
| ML inference serving | Python, C++, Rust | low-latency, small-footprint deployment |
| Browser frontend | TypeScript | compute-heavy WASM modules |
| Embedded firmware | C, Rust | memory safety matters and a HAL exists for your MCU |
| OS / kernels / hypervisors | C, Rust | new components; incremental adoption |
| Game engines | C++ | new engines (Bevy); tooling is less mature than Unreal or Unity |

Avoid universal rankings: the best language for a project depends on the
workload, the team, the ecosystem and its constraints.

## Official References

- Rust Platform Support: <https://doc.rust-lang.org/rustc/platform-support.html>
- Async book: <https://rust-lang.github.io/async-book/>
- Announcing `async fn` and return-position `impl Trait` in traits (Rust 1.75): <https://blog.rust-lang.org/2023/12/21/async-fn-rpit-in-traits.html>
- Miri: <https://github.com/rust-lang/miri>
- Unsafe Code Guidelines (aliasing models): <https://github.com/rust-lang/unsafe-code-guidelines>
- Cargo `--timings`: <https://doc.rust-lang.org/cargo/reference/timings.html>
