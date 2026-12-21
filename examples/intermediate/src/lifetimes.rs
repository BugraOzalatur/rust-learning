//! Lifetime annotations, elision and structs that borrow.
//!
//! Lifetimes do not change how long values live. They are constraints the
//! compiler checks: "this reference must not outlive that data".
//!
//! ```compile_fail,E0597
//! let r;
//! {
//!     let s = String::from("short-lived");
//!     r = &s;           // error[E0597]: `s` does not live long enough
//! }
//! println!("{r}");
//! ```

// ANCHOR: explicit
/// With two reference inputs, elision cannot tell which input the output
/// borrows from, so the relationship is spelled out: the result lives no
/// longer than *both* inputs.
#[must_use]
pub fn longer<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() >= b.len() { a } else { b }
}
// ANCHOR_END: explicit

// ANCHOR: independent
/// The output borrows only from `haystack`, so `needle` gets its own
/// lifetime. Callers can drop `needle` while keeping the result.
#[must_use]
pub fn after<'h>(haystack: &'h str, needle: &str) -> Option<&'h str> {
    haystack.find(needle).map(|i| &haystack[i + needle.len()..])
}
// ANCHOR_END: independent

// ANCHOR: borrowing_struct
/// A zero-copy tokenizer: tokens are slices of the input, not new `String`s.
/// The `'src` parameter ties every token to the buffer it came from.
#[derive(Debug)]
pub struct Tokens<'src> {
    rest: &'src str,
}

impl<'src> Tokens<'src> {
    /// Creates a tokenizer over `src`.
    #[must_use]
    pub fn new(src: &'src str) -> Self {
        Self { rest: src }
    }
}

impl<'src> Iterator for Tokens<'src> {
    type Item = &'src str;

    fn next(&mut self) -> Option<Self::Item> {
        let trimmed = self.rest.trim_start();
        if trimmed.is_empty() {
            return None;
        }
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        let (token, rest) = trimmed.split_at(end);
        self.rest = rest;
        Some(token)
    }
}
// ANCHOR_END: borrowing_struct

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_and_after() {
        assert_eq!(longer("abc", "de"), "abc");
        let hay = String::from("key=value");
        let found = {
            let needle = String::from("=");
            after(&hay, &needle) // needle dropped here; result still valid
        };
        assert_eq!(found, Some("value"));
    }

    #[test]
    fn tokens_borrow_the_source() {
        let src = String::from("  GET /index.html  HTTP/1.1 ");
        let tokens: Vec<&str> = Tokens::new(&src).collect();
        assert_eq!(tokens, ["GET", "/index.html", "HTTP/1.1"]);
        // Each token points into `src`: no copies were made.
        let range = src.as_bytes().as_ptr_range();
        assert!(tokens.iter().all(|t| range.contains(&t.as_ptr())));
    }
}
