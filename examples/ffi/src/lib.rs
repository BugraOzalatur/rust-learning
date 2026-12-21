//! FFI examples for `docs/32-interoperability`.
//!
//! Layering, as recommended for any binding:
//! - [`sys`]: raw `unsafe extern "C"` declarations matching `csrc/cstats.h` exactly.
//! - [`safe`]: a safe, idiomatic Rust API over them. This is all that callers use.
//! - [`export`]: Rust functions exported to C.

#[allow(unsafe_code)] // declarations of foreign functions are inherently unsafe
pub mod sys;

#[allow(unsafe_code)] // calls into `sys`; every call has a SAFETY comment
pub mod safe;

#[allow(unsafe_code)] // `#[unsafe(no_mangle)]` export and raw-pointer parameters
pub mod export;
