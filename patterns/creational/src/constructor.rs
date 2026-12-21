//! # Constructor conventions
//!
//! **Problem.** Rust has no special constructor syntax, so callers need predictable names.
//!
//! **Convention** (Rust API Guidelines, C-CTOR):
//! * `new` is infallible and cheap; it takes the essential arguments.
//! * `try_new` or `parse` is fallible and returns `Result`.
//! * `Default` is the "empty or typical" value, which works with `..Default::default()`.
//! * `From`/`TryFrom` are conversions, and they unlock `.into()` and `?` conversions.
//! * `with_capacity`-style names are for variations.
//!
//! **Avoid** a `new` that panics on invalid input; return `Result` from `try_new` instead.

/// A TCP port that is never 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Port(u16);

/// Error for an invalid [`Port`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidPort;

impl std::fmt::Display for InvalidPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("port must be in 1..=65535")
    }
}
impl std::error::Error for InvalidPort {}

impl Port {
    /// Fallible constructor.
    ///
    /// # Errors
    /// [`InvalidPort`] for 0.
    pub const fn try_new(n: u16) -> Result<Self, InvalidPort> {
        if n == 0 {
            Err(InvalidPort)
        } else {
            Ok(Self(n))
        }
    }

    /// Raw value.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Default for Port {
    fn default() -> Self {
        Self(8080)
    }
}

impl TryFrom<u16> for Port {
    type Error = InvalidPort;
    fn try_from(n: u16) -> Result<Self, Self::Error> {
        Self::try_new(n)
    }
}

impl From<Port> for u16 {
    fn from(p: Port) -> Self {
        p.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventions() {
        assert_eq!(Port::try_new(0), Err(InvalidPort));
        assert_eq!(Port::default().get(), 8080);
        let p: Port = 443.try_into().unwrap();
        assert_eq!(u16::from(p), 443);
    }
}
