//! Variables, mutability, constants, shadowing and primitive types.

// ANCHOR: constants
/// Constants are inlined at every use site. They need an explicit type and a
/// value that can be computed at compile time.
pub const MAX_RETRIES: u32 = 3;

/// A `static` has exactly one address for the whole program run. Use it when
/// identity matters (for example a lock or a large table), not for plain values.
pub static GREETING: &str = "hello";
// ANCHOR_END: constants

// ANCHOR: mutability
/// Bindings are immutable by default; `mut` opts in to mutation.
#[must_use]
pub fn sum_to(n: u32) -> u64 {
    let mut total: u64 = 0; // mutable: reassigned in the loop
    for i in 1..=n {
        total += u64::from(i); // lossless widening conversion, no `as`
    }
    total
}
// ANCHOR_END: mutability

// ANCHOR: shadowing
/// Shadowing creates a *new* binding, which may have a different type. It is
/// idiomatic for parsing or refining a value step by step.
///
/// # Errors
/// Returns the parse error if `input` is not an unsigned integer.
pub fn parse_port(input: &str) -> Result<u16, std::num::ParseIntError> {
    let input = input.trim(); // &str -> &str (trimmed view, no allocation)
    let port: u16 = input.parse()?; // &str -> u16
    Ok(port)
}
// ANCHOR_END: shadowing

// ANCHOR: overflow
/// Integer overflow panics in debug builds and wraps in release builds
/// (unless `overflow-checks` is enabled). Choose the semantics explicitly
/// when overflow is possible.
#[must_use]
pub fn overflow_semantics(a: u8, b: u8) -> (Option<u8>, u8, u8, (u8, bool)) {
    (
        a.checked_add(b),     // None on overflow
        a.saturating_add(b),  // clamps to u8::MAX
        a.wrapping_add(b),    // modular arithmetic
        a.overflowing_add(b), // (wrapped value, did_overflow)
    )
}
// ANCHOR_END: overflow

// ANCHOR: tuples_arrays
/// Tuples group values of different types; arrays hold `N` values of one type
/// with `N` known at compile time.
#[must_use]
pub fn min_max(values: [i32; 5]) -> (i32, i32) {
    let mut min = values[0];
    let mut max = values[0];
    for &v in &values[1..] {
        min = min.min(v);
        max = max.max(v);
    }
    (min, max)
}
// ANCHOR_END: tuples_arrays

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sum_is_triangular_number() {
        assert_eq!(sum_to(0), 0);
        assert_eq!(sum_to(100), 5050);
        // u32::MAX would also work (the u64 accumulator cannot overflow) but loops ~4e9
        // times in an unoptimized test build.
        let n = 1_000_000u64;
        assert_eq!(sum_to(1_000_000), n * (n + 1) / 2);
    }

    #[test]
    fn parse_port_trims_and_rejects_out_of_range() {
        assert_eq!(parse_port(" 8080\n"), Ok(8080));
        assert!(parse_port("70000").is_err());
        assert!(parse_port("-1").is_err());
    }

    #[test]
    fn overflow_is_explicit() {
        assert_eq!(overflow_semantics(250, 10), (None, 255, 4, (4, true)));
        assert_eq!(overflow_semantics(1, 2), (Some(3), 3, 3, (3, false)));
    }

    #[test]
    fn min_max_works_for_negative_values() {
        assert_eq!(min_max([3, -7, 12, 0, 5]), (-7, 12));
    }

    #[test]
    fn constants_are_usable() {
        assert_eq!(MAX_RETRIES, 3);
        assert_eq!(GREETING.len(), 5);
    }
}
