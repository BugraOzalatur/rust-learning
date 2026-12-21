# Learning Roadmap

Each stage lists what to read in this handbook, what to run, and an exit
criterion. ✅ = available now, 🕓 = planned (see `COVERAGE_MATRIX.md`).

## Stage 1: Foundations (1–2 weeks)
- ✅ [What Is Rust?](../docs/00-introduction/README.md), [Fundamentals](../docs/01-rust-fundamentals/README.md)
- ✅ Run: `cargo run -p beginner-examples --example tour`; read and modify `examples/beginner`.
- **Exit:** solve the chapter exercises; write a word-count CLI without `unwrap` on user input.

## Stage 2: Ownership (2–4 weeks)
- ✅ [Ownership and borrowing](../docs/05-ownership-borrowing/README.md), [Memory management](../docs/04-memory-management/README.md)
- ✅ Run: `cargo test -p intermediate-examples --doc` and read the `compile_fail` examples.
- **Exit:** explain E0382, E0499, E0502 and E0597 without looking them up; implement an index-based graph.

## Stage 3: Types and errors (2–3 weeks)
- ✅ [Type system](../docs/03-type-system/README.md), [Error handling](../docs/06-error-handling/README.md), [Design patterns](../docs/14-design-patterns/README.md)
- ✅ Study `crates/error-handling` and `applications/todo-cli` end to end.
- **Exit:** build a small CLI with typed errors, exit codes, property tests and atomic file writes.

## Stage 4: Internals (ongoing)
- ✅ [Compilation pipeline](../docs/02-language-internals/compilation-pipeline.md), [Runtime behavior](../docs/02-language-internals/runtime-behavior.md)
- ✅ Run: `cargo run -p memory-layout`; reproduce the asm experiment.
- **Exit:** predict whether an abstraction will be optimized away, then check it with `--emit=asm`.

## Stage 5: Concurrency and async (3–6 weeks)
- ✅ [Concurrency](../docs/08-concurrency/README.md), [Async internals](../docs/09-async-programming/README.md), [Async patterns](../docs/09-async-programming/patterns.md)
- ✅ Run: `cargo test -p concurrency-examples -p async-internals -p async-patterns`; the Loom command in docs/08.
- **Exit:** explain why the Relaxed mailbox is broken; build a bounded, cancel-safe, gracefully shutting-down worker service.

## Stage 6: Performance, unsafe and FFI
- ✅ [Measured benchmarks](../docs/10-performance/benchmarks.md) · 🕓 performance handbook, docs/11-unsafe-rust (Miri), docs/32-interoperability.

## Stage 7: Production systems
- 🕓 Architecture, production REST API, job system, data engine, security, observability, deployment.
