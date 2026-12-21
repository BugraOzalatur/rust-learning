//! Unsafe Rust done carefully, for `docs/11-unsafe-rust`.
//!
//! The workspace denies `unsafe_code`. Each module below opts out
//! **individually** with `#[allow(unsafe_code)]`, so the unsafe surface is easy
//! to find (`grep -rn "allow(unsafe_code)"`). Every `unsafe` block has a
//! `// SAFETY:` comment (enforced by `clippy::undocumented_unsafe_blocks`),
//! and every `unsafe fn` documents its caller obligations under `# Safety`.
//!
//! All tests run under Miri: `cargo +nightly miri test -p unsafe-rust`.

#[allow(unsafe_code)] // raw-pointer slice splitting; see module docs
pub mod split;

#[allow(unsafe_code)] // manual allocation; see module docs
pub mod mini_vec;

#[allow(unsafe_code)] // GlobalAlloc must be implemented with `unsafe impl`
pub mod counting_alloc;

#[allow(unsafe_code)] // MaybeUninit initialization
pub mod uninit;
