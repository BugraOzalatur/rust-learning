//! Walking an error's `source()` chain.

use std::error::Error;
use std::fmt::Write as _;

/// Iterates over `err` and every transitive [`Error::source`], outermost first.
///
/// ```
/// use std::io;
/// let inner = io::Error::other("disk full");
/// let outer = error_handling::AppError::internal(inner);
/// let messages: Vec<String> = error_handling::chain(&outer).map(|e| e.to_string()).collect();
/// assert_eq!(messages, ["an internal error occurred", "disk full"]);
/// ```
pub fn chain<'a>(
    err: &'a (dyn Error + 'static),
) -> impl Iterator<Item = &'a (dyn Error + 'static)> {
    // `|&e|` copies the `&'a dyn Error` out, so `source()` borrows for `'a`,
    // not for the closure argument's shorter lifetime.
    std::iter::successors(Some(err), |&e| e.source())
}

/// Renders the full chain as `outer: middle: inner`, for **logs only**.
///
/// The result may contain internal details such as paths, hostnames or
/// query fragments. Never send it to an untrusted client; use
/// [`crate::AppError::public_message`] for that.
#[must_use]
pub fn display_chain(err: &(dyn Error + 'static)) -> String {
    let mut out = String::new();
    for (i, e) in chain(err).enumerate() {
        if i > 0 {
            out.push_str(": ");
        }
        // Writing to a String cannot fail.
        let _ = write!(out, "{e}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, thiserror::Error)]
    #[error("level {0}")]
    struct Level(u8, #[source] Option<Box<Level>>);

    #[test]
    fn walks_nested_sources_in_order() {
        let err = Level(1, Some(Box::new(Level(2, Some(Box::new(Level(3, None)))))));
        assert_eq!(display_chain(&err), "level 1: level 2: level 3");
        assert_eq!(chain(&err).count(), 3);
    }

    #[test]
    fn single_error_has_no_separator() {
        let err = Level(9, None);
        assert_eq!(display_chain(&err), "level 9");
    }
}
