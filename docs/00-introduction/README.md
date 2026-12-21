# What Is Rust?

## Overview

Rust is a statically typed, compiled systems programming language. Its
central promise is **memory safety and data-race freedom without a garbage
collector**, checked at compile time, while keeping control over memory
layout, allocation and performance at the level of C and C++.

Rust started as a personal project of Graydon Hoare in 2006. Mozilla
sponsored it from 2009, Rust 1.0 shipped in May 2015, and since 2021 the
language has been stewarded by the independent Rust Foundation and governed
by the Rust Project's teams. Rust 1.0 came with a stability promise: code
that compiles on stable Rust keeps compiling on later stable releases, with
narrow, documented exceptions such as soundness fixes. Opt-in **editions**
(2015, 2018, 2021, 2024) make breaking syntax changes possible without
splitting the ecosystem, because crates of different editions link together.

## Why It Matters

Industry and academic data agree on one point: in large C and C++ codebases,
memory-safety bugs (use-after-free, buffer overflows, data races) are a
dominant class of security vulnerabilities. For example, the Chromium
project and Microsoft have each publicly reported that about 70% of their
serious security bugs are memory-safety issues. Garbage-collected languages
remove most of these bugs but add a runtime, unpredictable pauses and less
control over layout. Rust targets the gap: **safety by default, control
when you need it.**

## The Problems Rust Attacks

| Problem in C/C++ | Rust mechanism | Checked when |
|---|---|---|
| Use-after-free, double free | Ownership plus move semantics: exactly one owner frees a value | Compile time |
| Dangling references | Borrow checker and lifetimes | Compile time |
| Iterator invalidation | Shared XOR mutable borrowing | Compile time |
| Data races | `Send`/`Sync` auto traits plus borrowing rules | Compile time |
| Buffer overflow | Bounds-checked indexing; slices carry their length | Runtime (panic), often optimized away |
| Null-pointer dereference | No null references; `Option<T>` instead | Compile time |
| Uninitialized memory | Definite-initialization analysis | Compile time |
| Forgotten error handling | `Result` is `#[must_use]`; `?` makes propagation explicit and cheap | Compile time (warning) |
| Resource leaks (files, locks) | RAII: `Drop` runs when the owner goes out of scope | Compile time (inserted), runtime (executed) |

What Rust does **not** prevent: logic bugs, deadlocks, memory leaks
(`Rc` cycles and `mem::forget` are *safe*), integer overflow in release
builds (it wraps unless overflow checks are enabled), panics, and anything
inside incorrect `unsafe` code. See
[Weaknesses and trade-offs](weaknesses-and-tradeoffs.md).

## Design Philosophy

1. **Safety by default, with an explicit escape hatch.** `unsafe` blocks
   unlock five extra capabilities, such as dereferencing raw pointers and
   calling `unsafe` functions. The programmer then takes on proof
   obligations that the compiler cannot check. Everything outside `unsafe`
   is guaranteed free of undefined behaviour, **as long as** the `unsafe`
   code it relies on is sound.
2. **Zero-cost abstractions.** You don't pay for what you don't use, and
   what you use couldn't be hand-coded much better. This is Bjarne
   Stroustrup's principle for C++, which Rust adopts. It is a goal, not a
   law; see [Strengths, §1](strengths.md#1-high-performance-native-execution)
   for a measured example and its limits.
3. **Explicitness.** Allocations, copies of non-`Copy` data (`clone()`),
   fallible operations (`Result`), mutability (`mut`) and lossy numeric
   conversions are visible at the call site.
4. **Make invalid states unrepresentable.** Algebraic data types, exhaustive
   `match` and private fields let types encode invariants (see
   [Type system](../03-type-system/README.md)).
5. **Fearless concurrency.** The ownership rules that prevent dangling
   pointers also prevent data races, so concurrency mistakes surface as
   compile errors instead of heisenbugs.
6. **Stability without stagnation.** New releases every six weeks, editions
   every three years, and nightly-only features are gated until stabilized.

## How It Works: Ownership-Based Resource Management

```mermaid
flowchart LR
    A["let s = String::from(&quot;hi&quot;)<br/>s owns a heap buffer"] --> B{"How is s used?"}
    B -->|"let t = s"| C["Move: t is the owner,<br/>s is unusable"]
    B -->|"f(&s)"| D["Shared borrow:<br/>read-only, many allowed"]
    B -->|"g(&mut s)"| E["Mutable borrow:<br/>exclusive, one at a time"]
    C --> F["Owner goes out of scope<br/>Drop frees the buffer once"]
    D --> F
    E --> F
```

Every value has exactly one owner. When the owner goes out of scope, the
compiler inserts a call to the value's destructor (`Drop`). Borrowing lends
access without transferring ownership. The borrow checker proves at compile
time that no borrow outlives its owner and that no data is mutated while it
is shared. This is the same idea as C++ RAII, enforced rather than
conventional. Details: [Ownership and borrowing](../05-ownership-borrowing/README.md).

## Rust and the Hardware

- **No runtime to speak of.** A Rust binary has a small startup routine,
  panic machinery and, when `std` is used, the platform's C runtime and
  allocator. There is no GC, no green-thread scheduler and no JIT. Async
  runtimes such as Tokio are ordinary libraries you opt into.
- **Predictable layout.** Values are stored inline (on the stack or inside
  other values) unless you explicitly box them. `#[repr(C)]` gives a
  C-compatible layout for FFI. See
  [Memory management](../04-memory-management/README.md), which shows real
  `size_of` output from this repository.
- **`no_std`.** The standard library is layered: `core` (no OS and no
  allocation), `alloc` (heap collections) and `std` (OS services).
  Firmware and kernels use `core` only.
- **LLVM backend.** rustc generates LLVM IR and relies on LLVM for
  optimization and machine code, which is why Rust reaches native
  performance on every LLVM-supported target (with alternative Cranelift
  and GCC backends in development). See the
  [compilation pipeline](../02-language-internals/compilation-pipeline.md).

## What Makes Rust Fundamentally Different

| Language family | Memory safety | Mechanism | Cost |
|---|---|---|---|
| C, C++ | No (opt-in tools: sanitizers, static analysis) | Programmer discipline | Bugs, CVEs |
| Java, C#, Go, Python, JS | Yes | Tracing GC or reference counting at runtime | Runtime, pauses, memory overhead, less layout control |
| **Rust** | Yes (outside `unsafe`) | Ownership and borrow checking **at compile time** | Learning curve, compile times, some patterns are harder to express |
| Zig | No, but with safer defaults (checked arithmetic and bounds in safe build modes) | Explicit allocators, runtime safety checks in debug | Use-after-free is still possible |

Rust is not the only language with *some* of these ideas (Cyclone,
linear and affine type systems, C++ smart pointers), but it is the first
mainstream language to combine them with a large production ecosystem.

## Summary

Rust moves the cost of memory and thread safety from runtime to compile time.
You pay with a stricter compiler and a steeper learning curve; in return a
large class of bugs disappears without runtime overhead. Read next:

- [Rust's strongest capabilities](strengths.md)
- [Weaknesses, trade-offs and when not to use Rust](weaknesses-and-tradeoffs.md)
- [Learning roadmap](../../resources/learning-roadmap.md)

## Official References

- The Rust Programming Language: <https://doc.rust-lang.org/book/>, ch. 4 "Understanding Ownership"
- The Rust Reference, "Behavior considered undefined": <https://doc.rust-lang.org/reference/behavior-considered-undefined.html>
- Rust 1.0 announcement and stability promise: <https://blog.rust-lang.org/2015/05/15/Rust-1.0.html>
- Edition Guide: <https://doc.rust-lang.org/edition-guide/>
- Rust Foundation: <https://foundation.rust-lang.org/>
- Chromium memory-safety statistics: <https://www.chromium.org/Home/chromium-security/memory-safety/>
