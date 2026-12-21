//! `Vec`, `HashMap`, the entry API and iterators.

use std::collections::HashMap;

// ANCHOR: word_frequency
/// Counts word frequencies with the entry API: one hash lookup per word.
/// Keys borrow from `text`, so no word is copied.
#[must_use]
pub fn word_frequency(text: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}
// ANCHOR_END: word_frequency

// ANCHOR: top_n
/// Returns the `n` most frequent words, sorted by count (descending) and then
/// alphabetically, so the output is deterministic despite `HashMap`'s random order.
#[must_use]
pub fn top_n<'a>(counts: &HashMap<&'a str, usize>, n: usize) -> Vec<(&'a str, usize)> {
    let mut entries: Vec<(&str, usize)> = counts.iter().map(|(w, c)| (*w, *c)).collect();
    entries.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    entries.truncate(n);
    entries
}
// ANCHOR_END: top_n

// ANCHOR: iterators
/// Iterator adapters are lazy and fuse into a single loop when compiled.
#[must_use]
pub fn sum_of_even_squares(values: &[i64]) -> i64 {
    values.iter().filter(|v| *v % 2 == 0).map(|v| v * v).sum()
}
// ANCHOR_END: iterators

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_and_top_n() {
        let counts = word_frequency("b a c a b a");
        assert_eq!(counts["a"], 3);
        assert_eq!(top_n(&counts, 2), vec![("a", 3), ("b", 2)]);
        assert_eq!(top_n(&counts, 10).len(), 3);
    }

    #[test]
    fn ties_are_alphabetical() {
        let counts = word_frequency("z y x");
        assert_eq!(top_n(&counts, 3), vec![("x", 1), ("y", 1), ("z", 1)]);
    }

    #[test]
    fn even_squares() {
        assert_eq!(sum_of_even_squares(&[1, 2, 3, 4]), 20);
        assert_eq!(sum_of_even_squares(&[]), 0);
        assert_eq!(sum_of_even_squares(&[-2]), 4);
    }
}
