//! Behavioral patterns, as they appear in idiomatic Rust.
//!
//! | Pattern | Module | Rust idiom |
//! |---|---|---|
//! | Strategy | [`strategy`] | A closure / `fn` pointer, a generic `S: Strategy`, or an enum |
//! | Observer | [`observer`] | Callbacks with explicit unsubscribe; or channels (decoupled, cross-thread) |
//! | Command (with undo) | [`command`] | An `enum` of commands + an `apply`/`invert` pair |
//! | State | [`state`] | `enum` + `match` returning the next state (runtime-driven) |
//! | Visitor | [`visitor`] | Usually just `match` on an enum; a `Visitor` trait when traversal is reused |
//! | Chain of responsibility | [`chain`] | A `Vec` of handlers / middleware returning `Continue` or `Stop` |
//! | Iterator | — | Implement `Iterator` (see `examples/traits/src/iter.rs`) |

pub mod chain;
pub mod command;
pub mod observer;
pub mod state;
pub mod strategy;
pub mod visitor;
