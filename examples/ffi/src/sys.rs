//! Raw bindings, written by hand to match `csrc/cstats.h`. For large headers,
//! generate them with `bindgen` instead (see the chapter).

use std::ffi::{c_char, c_double, c_int, c_long, c_void};

// ANCHOR: sys
/// Opaque C type: only ever handled through a pointer. The zero-sized private
/// field and the marker make it impossible to construct in Rust, and make it
/// `!Send`, `!Sync` and `!Unpin` (the Rustonomicon's recommended pattern).
#[repr(C)]
pub struct CstatsAcc {
    _data: (),
    _marker: core::marker::PhantomData<(*mut u8, core::marker::PhantomPinned)>,
}

/// `cstats_visit_fn`: `extern "C"`, and `Option` so that NULL is representable.
pub type VisitFn = Option<unsafe extern "C" fn(user_data: *mut c_void, value: i32) -> c_int>;

// Edition 2024: `extern` blocks must be marked `unsafe`; individual items can then be
// marked `safe` when calling them has no preconditions.
unsafe extern "C" {
    /// See `cstats_sum` in `csrc/cstats.h`.
    pub fn cstats_sum(values: *const i32, len: usize) -> i64;
    /// See `cstats_strlen`: returns -1 if either pointer is NULL.
    pub fn cstats_strlen(s: *const c_char, out: *mut usize) -> c_int;
    /// See `cstats_greet`: snprintf semantics.
    pub fn cstats_greet(name: *const c_char, buf: *mut c_char, cap: usize) -> c_int;
    /// See `cstats_visit`: returns the stop index or -1.
    pub fn cstats_visit(
        values: *const i32,
        len: usize,
        cb: VisitFn,
        user_data: *mut c_void,
    ) -> c_long;

    /// No preconditions, so it can be declared `safe` and called without `unsafe`.
    pub safe fn cstats_acc_new() -> *mut CstatsAcc;
    /// `acc` must be live and not aliased mutably.
    pub fn cstats_acc_push(acc: *mut CstatsAcc, x: c_double);
    /// `acc` must be live.
    pub fn cstats_acc_count(acc: *const CstatsAcc) -> usize;
    /// `acc` must be live. NaN when empty.
    pub fn cstats_acc_mean(acc: *const CstatsAcc) -> c_double;
    /// Frees `acc` (NULL allowed). Must not be used afterwards.
    pub fn cstats_acc_free(acc: *mut CstatsAcc);

    /// C wrapper that calls the Rust-exported `rust_checksum`.
    pub fn cstats_call_rust_checksum(s: *const c_char) -> u32;
}
// ANCHOR_END: sys
