//! Streaming text statistics.
//!
//! [`Analyzer`] consumes input line by line ([`Analyzer::feed_line`] or [`Analyzer::read`]),
//! so memory is proportional to the number of *distinct* words, not to the input size.

use serde::Serialize;
use std::collections::HashMap;
use std::io::{self, BufRead};

/// Accumulates statistics.
#[derive(Debug, Default)]
pub struct Analyzer {
    lines: usize,
    words: usize,
    chars: usize,
    bytes: usize,
    sentences: usize,
    word_chars: usize,
    freq: HashMap<String, usize>,
    longest: String,
}

/// Final report.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// Lines.
    pub lines: usize,
    /// Words (runs of letters, digits, `'` and `-`, after trimming punctuation).
    pub words: usize,
    /// Unicode scalar values, excluding line terminators.
    pub chars: usize,
    /// UTF-8 bytes, excluding line terminators.
    pub bytes: usize,
    /// Sentences: count of `.`, `!` or `?` that end a word (a heuristic: "e.g." counts twice).
    pub sentences: usize,
    /// Distinct words (case-insensitive).
    pub unique_words: usize,
    /// Mean word length in characters (0 when there are no words).
    pub avg_word_len: f64,
    /// Longest word (first one wins on ties).
    pub longest_word: String,
    /// Estimated reading time at 230 words per minute, rounded up.
    pub reading_minutes: usize,
    /// Most frequent words, by count descending, then alphabetically.
    pub top: Vec<(String, usize)>,
}

/// Trims surrounding punctuation, keeping inner `'` and `-` (`don't`, `well-known`).
fn clean(token: &str) -> &str {
    token.trim_matches(|c: char| !c.is_alphanumeric())
}

impl Analyzer {
    /// Feeds one line (without its terminator).
    pub fn feed_line(&mut self, line: &str) {
        self.lines += 1;
        self.bytes += line.len();
        self.chars += line.chars().count();
        for raw in line.split_whitespace() {
            if raw.ends_with(['.', '!', '?']) && raw.chars().any(char::is_alphanumeric) {
                self.sentences += 1;
            }
            let word = clean(raw);
            if word.is_empty() {
                continue;
            }
            self.words += 1;
            let len = word.chars().count();
            self.word_chars += len;
            if len > self.longest.chars().count() {
                word.clone_into(&mut self.longest);
            }
            let key = word.to_lowercase();
            // `entry` needs an owned key; we have one anyway because of lowercasing.
            *self.freq.entry(key).or_insert(0) += 1;
        }
    }

    /// Reads all lines from `reader`.
    ///
    /// # Errors
    /// I/O errors, including invalid UTF-8 (`io::ErrorKind::InvalidData`).
    pub fn read(&mut self, reader: impl BufRead) -> io::Result<()> {
        for line in reader.lines() {
            self.feed_line(&line?);
        }
        Ok(())
    }

    /// Produces the report with the `top_n` most frequent words.
    #[must_use]
    pub fn report(&self, top_n: usize) -> Report {
        let mut top: Vec<(&str, usize)> = self.freq.iter().map(|(w, &c)| (w.as_str(), c)).collect();
        // Deterministic order: HashMap iteration order is random per process.
        top.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        top.truncate(top_n);
        #[expect(
            clippy::cast_precision_loss,
            reason = "word counts far below 2^52; display only"
        )]
        let avg_word_len = if self.words == 0 {
            0.0
        } else {
            self.word_chars as f64 / self.words as f64
        };
        Report {
            lines: self.lines,
            words: self.words,
            chars: self.chars,
            bytes: self.bytes,
            sentences: self.sentences,
            unique_words: self.freq.len(),
            avg_word_len,
            longest_word: self.longest.clone(),
            reading_minutes: self.words.div_ceil(230),
            top: top.into_iter().map(|(w, c)| (w.to_owned(), c)).collect(),
        }
    }
}

/// Convenience: analyzes a whole string.
///
/// ```
/// let r = text_analyzer::analyze("The cat. The dog!", 1);
/// assert_eq!((r.words, r.sentences), (4, 2));
/// assert_eq!(r.top, [("the".to_string(), 2)]);
/// ```
#[must_use]
pub fn analyze(text: &str, top_n: usize) -> Report {
    let mut a = Analyzer::default();
    for line in text.lines() {
        a.feed_line(line);
    }
    a.report(top_n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_words_and_punctuation() {
        let r = analyze(
            "Hello, world! Don't stop -- well-known \"quotes\".\n\nSecond line?",
            10,
        );
        assert_eq!(r.lines, 3);
        assert_eq!(r.words, 8, "`--` is not a word");
        assert_eq!(r.sentences, 3);
        assert_eq!(r.longest_word, "well-known");
        assert!(r.top.contains(&("don't".to_owned(), 1)));
        assert!(r.top.contains(&("quotes".to_owned(), 1)));
    }

    #[test]
    fn case_insensitive_and_deterministic_top() {
        let r = analyze("b a B A c b", 2);
        assert_eq!(r.top, [("b".to_owned(), 3), ("a".to_owned(), 2)]);
        assert_eq!(r.unique_words, 3);
    }

    #[test]
    fn unicode_counts_chars_not_bytes() {
        let r = analyze("Straße İstanbul ünïcödé", 3);
        assert_eq!(r.words, 3);
        assert_eq!(r.chars, 23);
        assert!(r.bytes > r.chars);
        assert_eq!(r.longest_word, "İstanbul", "8 chars beats ünïcödé (7)");
        assert!(r.top.iter().any(|(w, _)| w == "straße"));
        // Full Unicode lowercasing: 'İ' (U+0130) becomes "i\u{307}", two chars.
        assert!(r.top.iter().any(|(w, _)| w == "i\u{307}stanbul"));
    }

    #[test]
    fn empty_input() {
        let r = analyze("", 5);
        assert_eq!((r.words, r.avg_word_len, r.reading_minutes), (0, 0.0, 0));
        assert!(r.top.is_empty());
    }

    #[test]
    fn invalid_utf8_is_an_error_not_a_panic() {
        let mut a = Analyzer::default();
        let err = a.read(&b"ok\n\xff\xfe\n"[..]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
