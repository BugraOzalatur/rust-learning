//! Macros for `docs/12-macros`: declarative macros (`macro_rules!`) and the
//! `RedactedDebug` derive from `macros-derive`.
//!
//! The derive rejects enums at compile time:
//!
//! ```compile_fail
//! use macros_examples::RedactedDebug;
//! #[derive(RedactedDebug)]
//! enum NotSupported { A }
//! ```
//!
//! and malformed attributes:
//!
//! ```compile_fail
//! use macros_examples::RedactedDebug;
//! #[derive(RedactedDebug)]
//! struct Bad { #[redact(always)] token: String }
//! ```
//!
//! `hash_map!` requires `key => value` pairs:
//!
//! ```compile_fail
//! let m = macros_examples::hash_map!{ "a", 1 };
//! ```

pub use macros_derive::RedactedDebug;

pub mod declarative;
