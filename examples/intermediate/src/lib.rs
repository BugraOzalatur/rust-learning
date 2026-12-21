//! Executable examples for docs chapters 03 (type system), 04 (memory),
//! 05 (ownership and borrowing) and 07 (generics and traits).
//!
//! Intentionally invalid code is written as `compile_fail` doctests, so
//! `cargo test --doc` proves that the compiler still rejects it.

pub mod dispatch;
pub mod lifetimes;
pub mod ownership;
pub mod smart_pointers;
pub mod type_driven;
