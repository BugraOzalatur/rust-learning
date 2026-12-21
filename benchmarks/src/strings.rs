//! Allocation strategies: cloning vs borrowing, pre-sizing, buffer reuse.

use std::fmt::Write as _;

// ANCHOR: clone_vs_borrow
/// Counts distinct long words by **cloning** each into an owned set.
#[must_use]
pub fn distinct_long_words_owned(words: &[String]) -> usize {
    let mut set = std::collections::HashSet::new();
    for w in words {
        if w.len() > 4 {
            set.insert(w.clone()); // one heap allocation per insertion attempt
        }
    }
    set.len()
}

/// Same result, **borrowing**: the set holds `&str` pointing into `words`.
#[must_use]
pub fn distinct_long_words_borrowed(words: &[String]) -> usize {
    let mut set = std::collections::HashSet::new();
    for w in words {
        if w.len() > 4 {
            set.insert(w.as_str()); // no allocation per word
        }
    }
    set.len()
}
// ANCHOR_END: clone_vs_borrow

// ANCHOR: buffers
/// Formats lines into a fresh `String` every call (allocates and grows repeatedly).
#[must_use]
pub fn render_fresh(rows: &[(u32, f64)]) -> String {
    let mut out = String::new();
    for (id, v) in rows {
        let _ = writeln!(out, "{id},{v:.3}"); // writing to a String cannot fail
    }
    out
}

/// Reuses a caller-owned buffer: `clear()` keeps the capacity, so steady-state calls don't allocate.
pub fn render_into(rows: &[(u32, f64)], out: &mut String) {
    out.clear();
    for (id, v) in rows {
        let _ = writeln!(out, "{id},{v:.3}");
    }
}
// ANCHOR_END: buffers

/// Deterministic word list with many repeats.
#[must_use]
pub fn sample_words(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("word{}", i % 1000)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_and_borrowed_agree() {
        let w = sample_words(5000);
        assert_eq!(distinct_long_words_owned(&w), 1000);
        assert_eq!(distinct_long_words_borrowed(&w), 1000);
    }

    #[test]
    fn buffer_reuse_produces_identical_output_and_keeps_capacity() {
        let rows: Vec<(u32, f64)> = (0..100).map(|i| (i, f64::from(i) / 3.0)).collect();
        let mut buf = String::new();
        render_into(&rows, &mut buf);
        assert_eq!(buf, render_fresh(&rows));
        let cap = buf.capacity();
        render_into(&rows, &mut buf);
        assert_eq!(buf.capacity(), cap, "no reallocation on reuse");
    }
}
