//! How async Rust works underneath, in std only and without `unsafe`.
//!
//! | Module | Shows |
//! |---|---|
//! | [`futures`] | Hand-written leaf futures: a timer driven by a helper thread, `yield_now`, `join` |
//! | [`state_machine`] | What the compiler generates for an `async fn`, written out by hand |
//! | [`block_on`] | The smallest correct executor: poll, park, unpark |
//! | [`executor`] | A multi-task, single-threaded executor with a run queue and `Wake`-based wakers |
//!
//! **Scope.** This is teaching code. There is no I/O reactor, timers spawn one OS
//! thread each, and there is no work stealing, cancellation, budgeting or fairness
//! guarantee. Use Tokio, smol or Embassy in real programs. `docs/09-async-programming`
//! explains what they add.

pub mod block_on;
pub mod executor;
pub mod futures;
pub mod state_machine;
