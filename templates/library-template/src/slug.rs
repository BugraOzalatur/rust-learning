use std::fmt;

/// A URL slug: lowercase ASCII letters, digits and single dashes; 1–64 bytes.
///
/// Invariant: every `Slug` value is valid (private field, validating constructor).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "String", into = "String"))]
pub struct Slug(String);

/// Why a slug could not be created.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SlugError {
    /// Nothing usable remained after normalization.
    #[error("input contains no letters or digits")]
    Empty,
    /// The result would exceed 64 bytes.
    #[error("slug would be {0} bytes; the maximum is 64")]
    TooLong(usize),
    /// Input to `TryFrom<String>` was not already in canonical slug form.
    #[error("{0:?} is not a canonical slug")]
    NotCanonical(String),
}

impl Slug {
    /// Normalizes free text into a slug.
    ///
    /// # Errors
    /// [`SlugError::Empty`] or [`SlugError::TooLong`].
    pub fn parse(input: &str) -> Result<Self, SlugError> {
        let mut out = String::with_capacity(input.len());
        for c in input.chars() {
            if c.is_ascii_alphanumeric() {
                out.push(c.to_ascii_lowercase());
            } else if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
        }
        while out.ends_with('-') {
            out.pop();
        }
        match out.len() {
            0 => Err(SlugError::Empty),
            n if n > 64 => Err(SlugError::TooLong(n)),
            _ => Ok(Self(out)),
        }
    }

    /// The slug text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Slug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Slug {
    type Error = SlugError;
    fn try_from(s: String) -> Result<Self, SlugError> {
        let slug = Self::parse(&s)?;
        // Deserialization must not silently change data: reject non-canonical input.
        if slug.0 == s {
            Ok(slug)
        } else {
            Err(SlugError::NotCanonical(s))
        }
    }
}

impl From<Slug> for String {
    fn from(s: Slug) -> Self {
        s.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            Slug::parse("  Rust 2024: Edition!! ").map(|s| s.to_string()),
            Ok("rust-2024-edition".into())
        );
        assert_eq!(Slug::parse("¿¡!?"), Err(SlugError::Empty));
        assert_eq!(Slug::parse(&"a".repeat(65)), Err(SlugError::TooLong(65)));
    }
}
