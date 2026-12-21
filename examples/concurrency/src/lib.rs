//! Executable examples for `docs/08-concurrency`.
//!
//! Everything here uses std threads or Rayon. Async lives in
//! `examples/async-internals` and `examples/async-patterns`.
//!
//! The [`atomics`] module also builds under Loom, a model checker that explores
//! every thread interleaving and memory-ordering outcome:
//! `RUSTFLAGS="--cfg loom" cargo test -p concurrency-examples --test loom --release`.

pub mod atomics;
#[cfg(not(loom))]
pub mod bounded_queue;
#[cfg(not(loom))]
pub mod channels;
#[cfg(not(loom))]
pub mod locks;
#[cfg(not(loom))]
pub mod parallel;
#[cfg(not(loom))]
pub mod scoped;
