//! Solutions to the exercises at the end of `docs/01-rust-fundamentals`.
//! Try them yourself first; the tests below are the specification.

use crate::control_flow::http_class;
use std::borrow::Cow;
use std::collections::HashMap;
use std::time::Duration;

// ANCHOR: retry_after
/// Exercise 1: like [`http_class`], but a 503 with a `Retry-After` value becomes
/// `"retry later"`. `Option<Duration>` models "header present or not" in the type, so no
/// sentinel value like 0 is needed.
#[must_use]
pub fn http_class_with_retry(status: u16, retry_after: Option<Duration>) -> &'static str {
    match (status, retry_after) {
        (503, Some(_)) => "retry later",
        _ => http_class(status),
    }
}
// ANCHOR_END: retry_after

// ANCHOR: initials
/// Exercise 2: initials of each word, uppercased, Unicode-aware.
///
/// `chars()` yields Unicode scalar values, so `É` is one character (slicing `&w[..1]` would
/// panic: `É` takes two bytes in UTF-8). `to_uppercase` returns an iterator because one
/// character can uppercase to several (`ß` → `SS`).
#[must_use]
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}
// ANCHOR_END: initials

// ANCHOR: case_insensitive
/// Exercise 3: case-insensitive word frequency. Words that are already lowercase are borrowed;
/// only words containing uppercase letters are allocated (`Cow`).
#[must_use]
pub fn word_frequency_ci(text: &str) -> HashMap<Cow<'_, str>, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        let key = if word.chars().any(char::is_uppercase) {
            Cow::Owned(word.to_lowercase())
        } else {
            Cow::Borrowed(word)
        };
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}
// ANCHOR_END: case_insensitive

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exercise_1_retry_after() {
        assert_eq!(
            http_class_with_retry(503, Some(Duration::from_secs(30))),
            "retry later"
        );
        assert_eq!(http_class_with_retry(503, None), "server error");
        assert_eq!(
            http_class_with_retry(429, Some(Duration::from_secs(1))),
            "client error (retryable)"
        );
        assert_eq!(http_class_with_retry(200, None), "success");
    }

    #[test]
    fn exercise_2_initials() {
        assert_eq!(initials("Élodie Ünal"), "ÉÜ");
        assert_eq!(initials("  ada   lovelace "), "AL");
        assert_eq!(initials("ßtraße"), "SS", "one char can uppercase to two");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn exercise_3_case_insensitive_without_needless_allocation() {
        let counts = word_frequency_ci("The cat saw the CAT and the dog");
        assert_eq!(counts["the"], 3);
        assert_eq!(counts["cat"], 2);
        let owned = counts.keys().filter(|k| matches!(k, Cow::Owned(_))).count();
        // `entry` keeps the key that is already in the map. "the" was first inserted from "The"
        // (owned); "cat" was first inserted borrowed, and "CAT" found it. So exactly one key is owned.
        assert_eq!(owned, 1);
        assert!(counts.keys().any(|k| matches!(k, Cow::Borrowed("dog"))));
    }
}
