# Rust Engineering Handbook

A production-oriented knowledge base for Rust: how the language works,
why it works that way, and how to build, test, optimize and operate real
systems with it.

**How this book is built.** Every code sample in the chapters is included
from a crate in the repository and tested by `cargo test`. Intentionally
invalid code is kept as `compile_fail` doctests. Measurements state the
machine, toolchain and method used. Claims are labelled as language
guarantees, implementation details or recommendations.

**Where to start.**

- New to Rust: [What Is Rust?](00-introduction/README.md) →
  [Fundamentals](01-rust-fundamentals/README.md) →
  [Ownership](05-ownership-borrowing/README.md).
- Experienced: [Compilation pipeline](02-language-internals/compilation-pipeline.md),
  [Memory management](04-memory-management/README.md),
  [Error handling](06-error-handling/README.md).
- Deciding whether to use Rust: [Weaknesses and trade-offs](00-introduction/weaknesses-and-tradeoffs.md).

The handbook is being written incrementally. The repository's
`COVERAGE_MATRIX.md` lists which chapters are complete and which are planned.
