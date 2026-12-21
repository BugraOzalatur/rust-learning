//! Rust functions exported with the C ABI, callable from C.

// ANCHOR: export
/// FNV-1a 32-bit hash. Not cryptographic: a checksum to demonstrate the export.
#[must_use]
pub fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(0x811c_9dc5_u32, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// C entry point for [`checksum`]: `uint32_t rust_checksum(const uint8_t *data, size_t len);`
///
/// # Safety
/// `data` must be valid for reads of `len` bytes, or `len` must be 0 (then `data` may be NULL).
#[unsafe(no_mangle)] // edition 2024: `no_mangle` is an unsafe attribute (symbol clashes are UB)
pub unsafe extern "C" fn rust_checksum(data: *const u8, len: usize) -> u32 {
    if len == 0 {
        return checksum(&[]); // don't build a slice from a possibly-NULL pointer
    }
    // SAFETY: the caller guarantees `data` is valid for `len` reads (see `# Safety`), and
    // `len > 0` here, so `data` is non-null. The bytes are not mutated during the call.
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    // `extern "C"` functions abort if they panic, but `checksum` can't panic anyway.
    checksum(bytes)
}
// ANCHOR_END: export

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_known_vectors() {
        // Reference values for FNV-1a 32 (from the FNV specification's test suite).
        assert_eq!(checksum(b""), 0x811c_9dc5);
        assert_eq!(checksum(b"a"), 0xe40c_292c);
        assert_eq!(checksum(b"foobar"), 0xbf9c_f968);
    }

    #[test]
    fn exported_fn_handles_null_with_zero_len() {
        // SAFETY: len == 0, which the contract allows with a NULL pointer.
        assert_eq!(unsafe { rust_checksum(std::ptr::null(), 0) }, 0x811c_9dc5);
    }
}
