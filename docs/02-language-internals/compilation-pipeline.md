# How Rust Actually Works: The Compilation Pipeline

## Overview

This chapter follows a Rust program from source text to a running
process. It explains what each stage does, which errors come from which
stage, and how to inspect each intermediate form.

> **Implementation details can change.** The stage names below (HIR, THIR,
> MIR) describe how `rustc` is built today, as documented in the
> [rustc dev guide](https://rustc-dev-guide.rust-lang.org/). They are
> **not** language guarantees. The language is defined by its observable
> semantics (the Reference), not by these internals.

## The pipeline at a glance

```mermaid
flowchart TD
    SRC["Source .rs files"] --> LEX["Lexing<br/>(tokens)"]
    LEX --> PARSE["Parsing<br/>(AST)"]
    PARSE --> EXP["Macro expansion + name resolution<br/>(interleaved, fixed-point)"]
    EXP --> HIR["AST lowering → HIR<br/>(desugared: for→loop, ? →match, async→generator-like)"]
    HIR --> TC["Type collection, trait solving,<br/>type inference & checking"]
    TC --> THIR["THIR<br/>(fully typed; exhaustiveness checking)"]
    THIR --> MIR["MIR building<br/>(control-flow graph)"]
    MIR --> BCK["Borrow checking (on MIR)"]
    BCK --> MOPT["MIR passes: drop elaboration,<br/>const eval, MIR optimizations"]
    MOPT --> MONO["Monomorphization collection<br/>(which generic instances exist)"]
    MONO --> CG["Codegen → LLVM IR<br/>(per codegen unit)"]
    CG --> LLVM["LLVM optimization passes"]
    LLVM --> OBJ["Machine code → object files (.o)"]
    OBJ --> LINK["Linking<br/>(system linker / rust-lld)"]
    LINK --> BIN["Executable / library"]
```

rustc is built around **queries** ("type of item X", "MIR of function
Y") whose results are memoized and cached on disk. Incremental
compilation is built on that cache. The real execution order is therefore
demand-driven rather than strictly linear, but the diagram shows the
logical dependencies.

## Stage by stage

| Stage | What happens | Typical errors raised here |
|---|---|---|
| **Lexing** | Bytes become tokens: identifiers, literals, punctuation, lifetimes. | Unterminated string, invalid character |
| **Parsing** | Tokens become an **AST** (abstract syntax tree). Macro invocations remain unexpanded token trees. | `expected one of ...`, mismatched delimiters |
| **Macro expansion and name resolution** | `macro_rules!`, procedural macros and `#[derive]` run, and paths (`std::fmt::Display`) are resolved to definitions. The two steps interleave until a fixed point, because macros can define items that other macros use. | `cannot find macro`, `unresolved import`, proc-macro panics |
| **HIR** (High-level IR) | A desugared AST: `for` becomes `loop` + `match` on `IntoIterator::next`, `?` becomes a `match` on `Try`, and `async fn` becomes a function returning an anonymous future type. | — |
| **Type checking** | Collects signatures, solves trait obligations, infers types inside function bodies, checks coherence (orphan rules) and well-formedness. | `E0308 mismatched types`, `E0277 trait bound not satisfied`, `E0599 no method named` |
| **THIR** (Typed HIR) | A fully typed, further-desugared tree (method calls become function calls, auto-refs are explicit). Pattern **exhaustiveness** and unsafety checking run here. | `E0004 non-exhaustive patterns`, `E0133 unsafe operation requires unsafe block` |
| **MIR** (Mid-level IR) | A control-flow graph of basic blocks with simple statements on numbered locals (`_1`, `_2`), explicit drops and explicit borrows. | — |
| **Borrow checking** | Runs on MIR (non-lexical lifetimes). It proves that every borrow is valid for as long as it is used, that there is no mutation while something is shared, that nothing is used after a move, and that everything is initialized before use. | `E0382 use of moved value`, `E0499`/`E0502` conflicting borrows, `E0597 does not live long enough` |
| **Drop elaboration and MIR passes** | Decides exactly where destructors run, adding runtime drop flags when a value is moved only on some paths. `const` items and `const fn` calls in constant contexts are evaluated by the MIR interpreter (CTFE). MIR optimizations such as inlining and constant propagation run. | `E0080 evaluation of constant value failed` |
| **Monomorphization** | Finds every concrete instance of generic code that is needed (`Vec<u8>::push`, `Vec<String>::push`, ...). Each instance gets its own copy. Post-monomorphization errors are rare, but they exist (for example const-eval failures in generic constants). | Rare: const-eval failures in generic contexts |
| **Codegen** | Each codegen unit's MIR is translated to **LLVM IR**. Alternative backends exist: Cranelift, aimed at faster debug builds, and GCC (`rustc_codegen_gcc`); both are in development. | — |
| **LLVM** | Optimization passes (inlining, SROA, loop vectorization, ...), then instruction selection and machine code emission into object files. | Very rare (LLVM bugs) |
| **Linking** | Object files plus `.rlib` files of dependencies are combined by the linker (`cc`/`ld`, `link.exe`, or `rust-lld`, which has been the default for `x86_64-unknown-linux-gnu` since Rust 1.90). | `undefined reference`, missing system libraries |

### Why the borrow checker runs on MIR

On MIR, every borrow, move and use is an explicit statement in a
control-flow graph, so "is this borrow still live here?" becomes a
dataflow question. That is what made **non-lexical lifetimes** possible
(Rust 2018): a borrow ends at its last use, not at the end of its lexical
scope. The next-generation analysis, **Polonius**, is under development
and available on nightly (`-Zpolonius`). It is not part of stable Rust.

### Monomorphization and its consequences

```mermaid
flowchart LR
    G["fn largest&lt;T: PartialOrd&gt;(xs: &[T]) -> &T"] --> I1["largest::&lt;i32&gt;"]
    G --> I2["largest::&lt;f64&gt;"]
    G --> I3["largest::&lt;String&gt;"]
    I1 --> M["Each instance is optimized and<br/>inlined independently"]
    I2 --> M
    I3 --> M
```

- **Pro.** Static dispatch with full inlining. This is where zero-cost
  abstractions come from.
- **Con.** Compile time and binary size grow with the number of
  instances. A common mitigation is the "inner function" trick: a thin
  generic wrapper converts to a concrete type and calls a non-generic inner
  function, as `std::fs::read` does with `AsRef<Path>`.

## Inspecting compiler output

| Want to see | Command | Stable? |
|---|---|---|
| Expanded macros | `cargo expand` (third-party `cargo-expand`; uses a nightly toolchain under the hood), or `rustc -Zunpretty=expanded` | Nightly / third party |
| HIR / THIR | `rustc -Zunpretty=hir`, `-Zunpretty=thir-tree` | Nightly only |
| MIR | `rustc --emit=mir` / `cargo rustc -- --emit=mir`; also the "MIR" button on play.rust-lang.org | `--emit=mir` is a stable flag, but its **output format is unstable** |
| LLVM IR | `cargo rustc --release -- --emit=llvm-ir` | Stable flag |
| Assembly | `cargo rustc --release -- --emit=asm`, or `cargo asm` (third-party `cargo-show-asm`), or Compiler Explorer (godbolt.org) | Stable flag / third party |
| Symbols | `nm -C target/release/app` (Linux), `nm target/release/app` (macOS), `objdump -d` | OS tools |
| Size by crate/function | `cargo bloat --release --crates` (third party) | Third party |
| Dependency tree | `cargo tree`, `cargo tree -d` (duplicates), `cargo tree -i serde` (who depends on serde) | Stable, built in |
| Build timings | `cargo build --timings` | Stable, built in |

### Reproducible experiment: does `iter().fold` cost more than a `while` loop?

The commands below were run in this repository on 2026-12-12 with
`rustc 1.100.1`, `aarch64-apple-darwin`, on an Apple M5.

```rust
// zc.rs
#[unsafe(no_mangle)] // edition 2024: no_mangle is an unsafe attribute
pub fn sum_loop(v: &[u32]) -> u32 {
    let mut s = 0u32;
    let mut i = 0;
    while i < v.len() { s = s.wrapping_add(v[i]); i += 1; }
    s
}

#[unsafe(no_mangle)]
pub fn sum_iter(v: &[u32]) -> u32 {
    v.iter().fold(0u32, |a, &x| a.wrapping_add(x))
}
```

```bash
rustc --edition 2024 --crate-type=lib -O --emit=asm,llvm-ir,mir zc.rs
rustc --edition 2024 --crate-type=lib -C opt-level=0 --emit=asm -o zc0.s zc.rs
```

**Observed (not a benchmark: this compares instruction streams, not timings):**

- At `-O`, both functions compile to **72 lines** of assembly. After
  label normalization the bodies differ only in the order of two
  independent instructions. Both are auto-vectorized: the hot loop loads
  four 128-bit registers per iteration (`ldp q4, q5`) and adds four `u32`
  lanes at a time (`add.4s`).
- In MIR (`zc.mir`), `sum_iter` already shows
  `scope 1 (inlined core::slice::<impl [u32]>::iter)`, so MIR inlining
  happened before LLVM ran.
- At `opt-level=0`, `sum_iter` is just two calls, one to `iter()` and one
  to `Iterator::fold`, with nothing inlined. This is why debug builds of
  iterator-heavy code are slow, and why benchmarks must use `--release`.
- The symbols appear in **v0 mangling** (`__RNv...`); `rustfilt` or
  `c++filt` (partial support) demangle them.

**Bounds checks.** `sum_loop` indexes `v[i]`, but `i < v.len()` lets LLVM
prove the check unnecessary, so no panic branch remains. This is common,
not guaranteed. If a bounds check survives in a hot loop, iterate over
the slice, or re-slice it once (`let v = &v[..n];`) so the compiler can see
the bound.

## From binary to running process

1. **Loading.** The OS loader (`execve` on Linux, `dyld` on macOS) maps the
   ELF, Mach-O or PE segments into virtual memory and loads the shared
   libraries it needs (libc, and for Rust usually nothing else unless you
   use C dependencies).
2. **C runtime start.** `_start` → libc initialization → the `main`
   symbol, which rustc generates.
3. **Rust runtime start.** `std`'s `lang_start` sets up stack-overflow
   guard handling on supported platforms, stores the arguments, names the
   main thread, then calls **your** `fn main`. It catches a panic that
   escapes `main` and turns it into exit code 101. (`#![no_main]` and
   `#![no_std]` skip all of this.)
4. **Execution.** Your code runs on the CPU. Heap requests go through the
   global allocator (the system `malloc` by default), and I/O goes
   through `std` → libc or OS APIs → system calls.
5. **Exit.** Returning from `main` drops its locals, flushes `stdout` when
   `std`'s cleanup runs, and returns the exit code (a `Termination`
   implementation: `()`, `ExitCode` or `Result<(), E: Debug>`).
   `std::process::exit` skips destructors on the current stack.

Continue with [Runtime behavior](runtime-behavior.md).

## Official References

- rustc dev guide, "Overview of the compiler": <https://rustc-dev-guide.rust-lang.org/overview.html>
- rustc dev guide, "The MIR": <https://rustc-dev-guide.rust-lang.org/mir/index.html>
- rustc dev guide, "Monomorphization": <https://rustc-dev-guide.rust-lang.org/backend/monomorph.html>
- rustc book, `--emit`: <https://doc.rust-lang.org/rustc/command-line-arguments.html#--emit-specifies-the-types-of-output-files-to-generate>
- RFC 2094, non-lexical lifetimes: <https://rust-lang.github.io/rfcs/2094-nll.html>
- RFC 2603, v0 symbol mangling: <https://rust-lang.github.io/rfcs/2603-rust-symbol-name-mangling-v0.html>
- Edition guide, "Unsafe attributes": <https://doc.rust-lang.org/edition-guide/rust-2024/unsafe-attributes.html>
- Polonius: <https://github.com/rust-lang/polonius>
