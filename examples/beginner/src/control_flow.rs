//! Expressions, statements, `if`, loops, labels and `match`.

// ANCHOR: if_expression
/// `if` is an expression: both branches produce a value of the same type.
#[must_use]
pub fn classify(n: i64) -> &'static str {
    if n < 0 {
        "negative"
    } else if n == 0 {
        "zero"
    } else {
        "positive"
    }
}
// ANCHOR_END: if_expression

// ANCHOR: loop_value
/// `loop` can return a value through `break value`.
/// Returns the first power of two that is greater than or equal to `n`.
#[must_use]
pub fn next_power_of_two(n: u32) -> Option<u32> {
    let mut candidate: u32 = 1;
    loop {
        if candidate >= n {
            break Some(candidate);
        }
        candidate = candidate.checked_mul(2)?; // `?` on Option returns None on overflow
    }
}
// ANCHOR_END: loop_value

// ANCHOR: labels
/// Labelled `break` exits nested loops without flag variables.
/// Returns the first matching index pair in outer-loop order (O(n²); fine for an example).
#[must_use]
pub fn find_pair_with_sum(values: &[i32], target: i32) -> Option<(usize, usize)> {
    let mut found = None;
    'outer: for (i, a) in values.iter().enumerate() {
        for (j, b) in values.iter().enumerate().skip(i + 1) {
            if a + b == target {
                found = Some((i, j));
                break 'outer;
            }
        }
    }
    found
}
// ANCHOR_END: labels

// ANCHOR: match_guards
/// Client errors that are worth retrying (Request Timeout, Too Many Requests).
const RETRYABLE_CLIENT_ERRORS: [u16; 2] = [408, 429];

/// `match` must be exhaustive. Arms are tried top to bottom, so specific
/// patterns go before general ranges. `name @ pattern` binds the matched
/// value so that a guard (`if ...`) can inspect it.
#[must_use]
pub fn http_class(status: u16) -> &'static str {
    match status {
        100..=199 => "informational",
        200..=299 => "success",
        304 => "not modified",
        300..=399 => "redirection",
        code @ 400..=499 if RETRYABLE_CLIENT_ERRORS.contains(&code) => "client error (retryable)",
        400..=499 => "client error",
        500..=599 => "server error",
        _ => "invalid",
    }
}
// ANCHOR_END: match_guards

// ANCHOR: while_let
/// `while let` loops for as long as a pattern matches.
#[must_use]
pub fn drain_stack(mut stack: Vec<u32>) -> Vec<u32> {
    let mut out = Vec::with_capacity(stack.len());
    while let Some(top) = stack.pop() {
        out.push(top);
    }
    out
}
// ANCHOR_END: while_let

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_covers_all_signs() {
        assert_eq!(classify(-5), "negative");
        assert_eq!(classify(0), "zero");
        assert_eq!(classify(i64::MAX), "positive");
    }

    #[test]
    fn next_power_handles_edges() {
        assert_eq!(next_power_of_two(0), Some(1));
        assert_eq!(next_power_of_two(17), Some(32));
        assert_eq!(next_power_of_two(1 << 31), Some(1 << 31));
        assert_eq!(next_power_of_two((1 << 31) + 1), None);
    }

    #[test]
    fn pair_search() {
        // Returns the first pair in outer-loop order: 1 + 9 is found before 4 + 6.
        assert_eq!(find_pair_with_sum(&[1, 4, 6, 9], 10), Some((0, 3)));
        assert_eq!(find_pair_with_sum(&[2, 4, 6], 10), Some((1, 2)));
        assert_eq!(find_pair_with_sum(&[1, 2], 10), None);
        assert_eq!(find_pair_with_sum(&[], 0), None);
    }

    #[test]
    fn http_classes() {
        assert_eq!(http_class(204), "success");
        assert_eq!(http_class(304), "not modified");
        assert_eq!(http_class(301), "redirection");
        assert_eq!(http_class(429), "client error (retryable)");
        assert_eq!(http_class(404), "client error");
        assert_eq!(http_class(503), "server error");
        assert_eq!(http_class(42), "invalid");
    }

    #[test]
    fn drain_reverses() {
        assert_eq!(drain_stack(vec![1, 2, 3]), vec![3, 2, 1]);
    }
}
