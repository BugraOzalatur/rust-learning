//! Pure logic: no wasm-bindgen types, no I/O.

use std::fmt;

/// Text statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Whitespace-separated words.
    pub words: usize,
    /// Lines (a trailing newline does not start a new line).
    pub lines: usize,
    /// Unicode scalar values.
    pub chars: usize,
}

/// Computes [`Stats`].
#[must_use]
pub fn stats(text: &str) -> Stats {
    Stats {
        words: text.split_whitespace().count(),
        lines: text.lines().count(),
        chars: text.chars().count(),
    }
}

/// Invalid wrap width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidthError(pub usize);

impl fmt::Display for WidthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "width must be 1..=1000, got {}", self.0)
    }
}

impl std::error::Error for WidthError {}

/// Greedy word wrap. Words longer than `width` get a line of their own (never split).
/// Width is measured in Unicode scalar values.
///
/// # Errors
/// [`WidthError`] if `width` is 0 or above 1000 (bounds untrusted input from the page).
pub fn wrap(text: &str, width: usize) -> Result<String, WidthError> {
    if !(1..=1000).contains(&width) {
        return Err(WidthError(width));
    }
    let mut out = String::with_capacity(text.len());
    for (i, para) in text.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let mut col = 0;
        for word in para.split_whitespace() {
            let len = word.chars().count();
            if col > 0 && col + 1 + len > width {
                out.push('\n');
                col = 0;
            } else if col > 0 {
                out.push(' ');
                col += 1;
            }
            out.push_str(word);
            col += len;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_greedily() {
        assert_eq!(
            wrap("the quick brown fox", 10),
            Ok("the quick\nbrown fox".into())
        );
        assert_eq!(wrap("a verylongword b", 4), Ok("a\nverylongword\nb".into()));
        assert_eq!(
            wrap("para one\npara two", 100),
            Ok("para one\npara two".into())
        );
        assert_eq!(
            wrap("ünï ćödé", 3),
            Ok("ünï\nćödé".into()),
            "width counts chars, not bytes"
        );
    }

    #[test]
    fn rejects_bad_widths() {
        assert_eq!(wrap("x", 0), Err(WidthError(0)));
        assert!(wrap("x", 1001).is_err());
    }

    #[test]
    fn counts() {
        assert_eq!(
            stats("one two\nthree\n"),
            Stats {
                words: 3,
                lines: 2,
                chars: 14
            }
        );
        assert_eq!(stats(""), Stats::default());
    }
}
