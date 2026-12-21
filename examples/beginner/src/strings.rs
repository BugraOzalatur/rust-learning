//! `String` vs `&str`, UTF-8 and slices.

// ANCHOR: accept_str
/// Accept `&str` when you only read text: callers can pass `&String`,
/// string literals or sub-slices without allocating.
#[must_use]
pub fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
}
// ANCHOR_END: accept_str

// ANCHOR: return_string
/// Return `String` when you create new text. The caller receives ownership.
#[must_use]
pub fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, word) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase()); // to_uppercase may yield >1 char (e.g. 'ß' -> "SS")
            out.extend(chars.flat_map(char::to_lowercase));
        }
    }
    out
}
// ANCHOR_END: return_string

// ANCHOR: utf8
/// Strings are UTF-8. `len()` counts **bytes**, not characters, and slicing
/// in the middle of a code point panics. Use `char_indices` to find valid
/// boundaries.
#[must_use]
pub fn truncate_chars(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => &text[..byte_idx], // byte_idx is a char boundary by construction
        None => text,
    }
}
// ANCHOR_END: utf8

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_words_from_any_string_source() {
        let owned = String::from("one two  three");
        assert_eq!(count_words(&owned), 3); // &String coerces to &str (Deref)
        assert_eq!(count_words("  "), 0);
        assert_eq!(count_words(&owned[4..]), 2);
    }

    #[test]
    fn title_case_handles_unicode() {
        assert_eq!(title_case("hello wORLD"), "Hello World");
        assert_eq!(title_case("ßtraße"), "SStraße");
        assert_eq!(title_case(""), "");
    }

    #[test]
    fn truncate_never_splits_code_points() {
        let s = "héllo🦀";
        assert_eq!(s.len(), 10); // bytes: h(1) é(2) llo(3) 🦀(4)
        assert_eq!(s.chars().count(), 6);
        assert_eq!(truncate_chars(s, 2), "hé");
        assert_eq!(truncate_chars(s, 6), s);
        assert_eq!(truncate_chars(s, 100), s);
    }
}
