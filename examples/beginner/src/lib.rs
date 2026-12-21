//! Executable examples for `docs/01-rust-fundamentals`.
//!
//! Every module is included by its documentation chapter through mdBook
//! `{{#include ...:ANCHOR}}` directives, so the code in the book is the code
//! that the tests run.
//!
//! Run the guided tour with `cargo run -p beginner-examples --example tour`.

pub mod collections;
pub mod control_flow;
pub mod data_modeling;
pub mod solutions;
pub mod strings;
pub mod variables;
