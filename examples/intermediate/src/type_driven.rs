//! Making invalid states unrepresentable: newtypes, smart constructors,
//! `PhantomData` units and the type-state pattern.

use std::fmt;
use std::marker::PhantomData;

// ANCHOR: newtype
/// A validated e-mail address. The field is private, so the only way to get
/// an `Email` is `Email::parse`, and every `Email` in the program passed
/// validation. (Real e-mail validation is more complex; this checks shape only.)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Email(String);

/// Why an e-mail address was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailError {
    /// Missing `@` or empty local/domain part.
    Malformed,
    /// Longer than 254 bytes (RFC 5321 path limit).
    TooLong,
}

impl Email {
    /// Validates and normalizes (trims, lowercases the domain).
    ///
    /// # Errors
    /// Returns [`EmailError`] when the input is not shaped like an address.
    pub fn parse(raw: &str) -> Result<Self, EmailError> {
        let raw = raw.trim();
        if raw.len() > 254 {
            return Err(EmailError::TooLong);
        }
        let (local, domain) = raw.split_once('@').ok_or(EmailError::Malformed)?;
        if local.is_empty() || domain.is_empty() || !domain.contains('.') || domain.contains('@') {
            return Err(EmailError::Malformed);
        }
        Ok(Self(format!("{local}@{}", domain.to_ascii_lowercase())))
    }

    /// Borrowed view.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
// ANCHOR_END: newtype

// ANCHOR: units
/// Zero-sized unit markers: `PhantomData<U>` costs no memory but makes
/// `Length<Meters>` and `Length<Feet>` different types.
/// `Length<Meters>` and `Length<Feet>` are different types, so mixing them
/// does not compile:
///
/// ```compile_fail,E0308
/// use intermediate_examples::type_driven::{Length, Meters, Feet};
/// let m: Length<Meters> = Length::new(1.0);
/// let f: Length<Feet> = Length::new(1.0);
/// let _ = m + f; // error[E0308]: mismatched types
/// ```
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Length<U> {
    value: f64,
    _unit: PhantomData<U>,
}

/// Metres marker.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum Meters {}
/// Feet marker.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum Feet {}

impl<U> Length<U> {
    /// Wraps a raw value in unit `U`.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self {
            value,
            _unit: PhantomData,
        }
    }
    /// Raw value.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.value
    }
}

impl<U> std::ops::Add for Length<U> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.value + rhs.value) // only same-unit addition type-checks
    }
}

impl From<Length<Feet>> for Length<Meters> {
    fn from(f: Length<Feet>) -> Self {
        Self::new(f.value * 0.3048)
    }
}
// ANCHOR_END: units

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_validation() {
        assert_eq!(
            Email::parse(" Bob@Example.COM ").unwrap().as_str(),
            "Bob@example.com"
        );
        assert_eq!(Email::parse("no-at-sign"), Err(EmailError::Malformed));
        assert_eq!(Email::parse("@x.io"), Err(EmailError::Malformed));
        assert_eq!(Email::parse("a@localhost"), Err(EmailError::Malformed));
        assert_eq!(
            Email::parse(&format!("{}@x.io", "a".repeat(260))),
            Err(EmailError::TooLong)
        );
    }

    #[test]
    fn phantom_units_are_zero_cost() {
        assert_eq!(
            std::mem::size_of::<Length<Meters>>(),
            std::mem::size_of::<f64>()
        );
        let total: Length<Meters> = Length::new(1.0) + Length::<Feet>::new(10.0).into();
        assert!((total.value() - 4.048).abs() < 1e-9);
    }
}
