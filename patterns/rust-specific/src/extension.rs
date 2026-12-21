//! # Extension traits
//!
//! **Problem.** You want a convenient method on a type you don't own
//! (`str`, `Result`, `Iterator`). Inherent `impl` blocks on foreign types
//! are forbidden by coherence rules.
//!
//! **Solution.** Define a trait with the method and implement it for the
//! foreign type. Callers opt in with `use crate::extension::StrExt;`. By
//! convention the name ends in `Ext` (compare `futures::StreamExt` and
//! `itertools::Itertools`).
//!
//! **Drawbacks.** Methods are invisible until the trait is imported, which
//! hurts discoverability. Name clashes with future std methods are possible:
//! if std adds `str::truncate_ellipsis`, the inherent method wins silently.
//! Pick specific names.
//!
//! **Blanket implementations** (`impl<I: Iterator> IterExt for I`) extend a
//! whole family of types at once.

/// Extra string helpers.
pub trait StrExt {
    /// Truncates to at most `max_chars` characters and appends `…` if
    /// anything was cut. Never splits a UTF-8 code point.
    fn truncate_ellipsis(&self, max_chars: usize) -> String;
}

impl StrExt for str {
    fn truncate_ellipsis(&self, max_chars: usize) -> String {
        match self.char_indices().nth(max_chars) {
            None => self.to_owned(),
            Some((idx, _)) => format!("{}…", &self[..idx]),
        }
    }
}

/// Blanket extension for every iterator of `Result`s.
pub trait ResultIterExt<T, E>: Iterator<Item = Result<T, E>> + Sized {
    /// Splits into successes and failures, keeping the order inside each list.
    fn partition_results(self) -> (Vec<T>, Vec<E>) {
        let mut ok = Vec::new();
        let mut err = Vec::new();
        for item in self {
            match item {
                Ok(v) => ok.push(v),
                Err(e) => err.push(e),
            }
        }
        (ok, err)
    }
}

impl<I, T, E> ResultIterExt<T, E> for I where I: Iterator<Item = Result<T, E>> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation() {
        assert_eq!("hello".truncate_ellipsis(10), "hello");
        assert_eq!("hello".truncate_ellipsis(3), "hel…");
        assert_eq!("🦀🦀🦀".truncate_ellipsis(1), "🦀…");
    }

    #[test]
    fn partition() {
        let (ok, err) = ["1", "x", "3"]
            .iter()
            .map(|s| s.parse::<i32>())
            .partition_results();
        assert_eq!(ok, [1, 3]);
        assert_eq!(err.len(), 1);
    }
}
