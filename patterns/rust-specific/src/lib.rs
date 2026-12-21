//! Patterns that exist because of Rust's ownership and type system.
//!
//! | Pattern | Module | One-line summary |
//! |---|---|---|
//! | Type-state | [`typestate`] | encode a state machine in types; invalid transitions don't compile |
//! | RAII guard | [`raii_guard`] | tie cleanup to `Drop` so it runs on every exit path, including `?` and panics |
//! | Sealed trait | [`sealed`] | public trait that downstream crates cannot implement |
//! | Extension trait | [`extension`] | add methods to foreign types without wrappers |

pub mod extension;
pub mod raii_guard;
pub mod sealed;
pub mod typestate;
