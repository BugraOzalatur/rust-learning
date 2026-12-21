//! Safe wrappers. Each function upholds the C side's documented preconditions,
//! so callers can't cause UB through this API.

use crate::sys;
use std::ffi::{CStr, CString, NulError, c_char, c_int, c_void};
use std::ptr::NonNull;

/// Sum of a slice, computed in C.
pub fn sum(values: &[i32]) -> i64 {
    // SAFETY: `values.as_ptr()` is valid for `values.len()` reads (it may be dangling but
    // non-null when empty, and C reads nothing when len == 0). C does not keep the pointer.
    unsafe { sys::cstats_sum(values.as_ptr(), values.len()) }
}

// ANCHOR: strings
/// Length of a C string, as computed by C's `strlen`.
pub fn c_strlen(s: &CStr) -> usize {
    let mut out = 0usize;
    // SAFETY: `s.as_ptr()` points to a NUL-terminated buffer that lives for the call (`&CStr`
    // guarantees both); `&mut out` is a valid, aligned `*mut usize`.
    let rc = unsafe { sys::cstats_strlen(s.as_ptr(), &mut out) };
    debug_assert_eq!(rc, 0, "both pointers are non-null");
    out
}

/// `"hello, <name>"`, built by C into a Rust-owned buffer.
///
/// # Errors
/// [`NulError`] if `name` contains an interior NUL byte. A Rust `&str` can contain `\0`;
/// a C string can't, so this is a real error case, not an `unwrap`.
pub fn greet(name: &str) -> Result<String, NulError> {
    let c_name = CString::new(name)?; // allocates, appends NUL, rejects interior NULs
    let mut buf = vec![0u8; 16];
    loop {
        // SAFETY: `c_name` is NUL-terminated and outlives the call; `buf` is valid for
        // `buf.len()` writes, and C (snprintf) writes at most `cap` bytes including the NUL.
        let needed = unsafe {
            sys::cstats_greet(
                c_name.as_ptr(),
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len(),
            )
        };
        let needed = usize::try_from(needed).expect("snprintf does not fail for %s");
        if needed < buf.len() {
            buf.truncate(needed);
            // Input was UTF-8 and the format string is ASCII, so the output is UTF-8.
            return Ok(String::from_utf8(buf).expect("valid UTF-8"));
        }
        buf.resize(needed + 1, 0); // grow and retry: the classic two-call C pattern
    }
}
// ANCHOR_END: strings

// ANCHOR: callback
/// Returns the index of the first element for which `pred` is true, using a C
/// function that takes a callback plus a `void *user_data`.
///
/// A panic in `pred` must not unwind into C; that would be UB with the `"C"` ABI. The
/// trampoline catches it, stops the iteration and re-raises it on the Rust side.
pub fn position<F: FnMut(i32) -> bool>(values: &[i32], pred: F) -> Option<usize> {
    struct State<F> {
        pred: F,
        panic: Option<Box<dyn std::any::Any + Send>>,
    }

    unsafe extern "C" fn trampoline<F: FnMut(i32) -> bool>(
        user_data: *mut c_void,
        value: i32,
    ) -> c_int {
        // SAFETY: `user_data` is the `&mut State<F>` passed below, still alive and not aliased
        // while C runs (C only passes it back to us, synchronously).
        let state = unsafe { &mut *user_data.cast::<State<F>>() };
        let pred = &mut state.pred;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pred(value))) {
            Ok(hit) => c_int::from(hit),
            Err(payload) => {
                state.panic = Some(payload);
                1 // stop iterating
            }
        }
    }

    let mut state = State { pred, panic: None };
    // SAFETY: the slice pointer/len pair is valid; `trampoline::<F>` matches `cstats_visit_fn`;
    // `user_data` points to `state`, which outlives the call; C never stores the callback.
    let idx = unsafe {
        sys::cstats_visit(
            values.as_ptr(),
            values.len(),
            Some(trampoline::<F>),
            (&raw mut state).cast::<c_void>(),
        )
    };
    if let Some(payload) = state.panic {
        std::panic::resume_unwind(payload);
    }
    usize::try_from(idx).ok() // -1 → None
}
// ANCHOR_END: callback

// ANCHOR: handle
/// Owning wrapper around the C `cstats_acc *`. RAII: `Drop` calls `cstats_acc_free`.
#[derive(Debug)]
pub struct Accumulator {
    ptr: NonNull<sys::CstatsAcc>,
}

/// The C allocation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllocError;

impl std::fmt::Display for AllocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("C allocation failed")
    }
}

impl std::error::Error for AllocError {}

impl Accumulator {
    /// Allocates a new accumulator in C.
    ///
    /// # Errors
    /// [`AllocError`] if C's `malloc` returned NULL.
    pub fn new() -> Result<Self, AllocError> {
        NonNull::new(sys::cstats_acc_new())
            .map(|ptr| Self { ptr })
            .ok_or(AllocError)
    }

    /// Adds a sample.
    pub fn push(&mut self, x: f64) {
        // SAFETY: `ptr` is a live accumulator from `cstats_acc_new` (type invariant), and
        // `&mut self` gives exclusive access, matching C's non-const pointer.
        unsafe { sys::cstats_acc_push(self.ptr.as_ptr(), x) }
    }

    /// Number of samples.
    pub fn count(&self) -> usize {
        // SAFETY: live pointer (type invariant); C only reads through the const pointer.
        unsafe { sys::cstats_acc_count(self.ptr.as_ptr()) }
    }

    /// Running mean, or `None` if empty (C returns NaN).
    pub fn mean(&self) -> Option<f64> {
        // SAFETY: as in `count`.
        let m = unsafe { sys::cstats_acc_mean(self.ptr.as_ptr()) };
        (!m.is_nan()).then_some(m)
    }
}

impl Drop for Accumulator {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from `cstats_acc_new`, and is freed exactly once, here.
        unsafe { sys::cstats_acc_free(self.ptr.as_ptr()) }
    }
}
// No `Send`/`Sync`: the C library makes no thread-safety promises, so the default
// (`!Send + !Sync`, from the raw pointer) is the honest choice.
// ANCHOR_END: handle

/// Has C call back into the exported Rust `rust_checksum`.
///
/// # Errors
/// [`NulError`] if `s` contains an interior NUL byte.
pub fn checksum_via_c(s: &str) -> Result<u32, NulError> {
    let c = CString::new(s)?;
    // SAFETY: `c` is NUL-terminated and outlives the call.
    Ok(unsafe { sys::cstats_call_rust_checksum(c.as_ptr()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_including_empty_and_large_values() {
        assert_eq!(sum(&[1, 2, 3]), 6);
        assert_eq!(sum(&[]), 0);
        assert_eq!(sum(&[i32::MAX, i32::MAX]), 2 * i64::from(i32::MAX));
    }

    #[test]
    fn strings_cross_the_boundary() {
        assert_eq!(c_strlen(c"hello"), 5);
        assert_eq!(c_strlen(c""), 0);
        assert_eq!(greet("Ada").as_deref(), Ok("hello, Ada"));
        let long = "x".repeat(100); // forces the grow-and-retry path
        assert_eq!(greet(&long).map(|s| s.len()), Ok(107));
        assert_eq!(greet("ünï").as_deref(), Ok("hello, ünï"));
        assert!(
            greet("a\0b").is_err(),
            "interior NUL is an error, not truncation"
        );
    }

    #[test]
    fn callbacks_with_closures_capturing_state() {
        let mut seen = Vec::new();
        let pos = position(&[3, 8, 5, 10], |v| {
            seen.push(v);
            v % 2 == 0 && v > 5
        });
        assert_eq!(pos, Some(1));
        assert_eq!(seen, [3, 8], "C stopped at the first hit");
        assert_eq!(position(&[1, 3], |v| v > 100), None);
    }

    #[test]
    #[should_panic(expected = "boom in callback")]
    fn panics_in_callbacks_do_not_unwind_through_c() {
        let _ = position(&[1, 2, 3], |v| {
            assert!(v != 2, "boom in callback");
            false
        });
    }

    #[test]
    fn opaque_handle_lifecycle() {
        let mut acc = Accumulator::new().expect("malloc");
        assert_eq!(acc.mean(), None);
        for x in [2.0, 4.0, 9.0] {
            acc.push(x);
        }
        assert_eq!(acc.count(), 3);
        assert!((acc.mean().expect("non-empty") - 5.0).abs() < 1e-12);
    } // Drop frees it; leak checkers (ASan/valgrind) would flag a missing free

    #[test]
    fn c_calls_back_into_rust() {
        assert_eq!(checksum_via_c("abc"), Ok(crate::export::checksum(b"abc")));
        assert_eq!(checksum_via_c(""), Ok(crate::export::checksum(b"")));
    }
}
