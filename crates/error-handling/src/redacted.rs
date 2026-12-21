//! A wrapper that keeps secrets out of logs and debug output.

use std::fmt;

/// Wraps a sensitive value so that `Debug` and `Display` print `[REDACTED]`.
///
/// This guards against *accidental* exposure, such as `{:?}` on a config
/// struct or a `tracing` field. It does **not** zero memory on drop and it
/// does not stop deliberate access through [`Redacted::expose`]. For
/// cryptographic keys, prefer a dedicated crate such as `secrecy` or
/// `zeroize` (see `docs/19-security`).
///
/// ```
/// use error_handling::Redacted;
/// #[derive(Debug)]
/// struct DbConfig { user: String, password: Redacted<String> }
///
/// let cfg = DbConfig { user: "app".into(), password: Redacted::new("s3cret".into()) };
/// let printed = format!("{cfg:?}");
/// assert!(!printed.contains("s3cret"));
/// assert_eq!(cfg.password.expose(), "s3cret");
/// ```
// ANCHOR: redacted
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// Wraps a value.
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// Borrows the secret. Named explicitly so that every access shows up in code review.
    pub const fn expose(&self) -> &T {
        &self.0
    }

    /// Consumes the wrapper and returns the secret.
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}
// ANCHOR_END: redacted

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_hide_value() {
        let r = Redacted::new("token-123");
        assert_eq!(format!("{r:?}"), "[REDACTED]");
        assert_eq!(format!("{r}"), "[REDACTED]");
        assert_eq!(format!("{:#?}", Some(r)), "Some(\n    [REDACTED],\n)");
    }
}
