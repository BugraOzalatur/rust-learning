//! Operator overloading for a domain type, done consistently.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Mul, Neg, Sub};

// ANCHOR: money
/// An amount in minor units (cents) of a single currency. Integer, so no
/// float rounding errors. (A multi-currency type should make `Add` fallible by
/// returning a `Result` from a named method instead; operators can't fail cleanly.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Cents(pub i64);

impl Add for Cents {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        // Overflow panics in debug and wraps in release by default. Money must never
        // wrap silently, so check explicitly.
        Self(self.0.checked_add(rhs.0).expect("money overflow"))
    }
}

impl Sub for Cents {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.checked_sub(rhs.0).expect("money overflow"))
    }
}

impl Neg for Cents {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.checked_neg().expect("money overflow"))
    }
}

/// Scaling by a quantity is meaningful; `Cents * Cents` is not, so it isn't implemented.
impl Mul<i64> for Cents {
    type Output = Self;
    fn mul(self, qty: i64) -> Self {
        Self(self.0.checked_mul(qty).expect("money overflow"))
    }
}

impl AddAssign for Cents {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

/// `iter.sum::<Cents>()`, for both owned and borrowed items.
impl Sum for Cents {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self(0), Add::add)
    }
}

impl<'a> Sum<&'a Cents> for Cents {
    fn sum<I: Iterator<Item = &'a Self>>(iter: I) -> Self {
        iter.copied().sum()
    }
}

impl fmt::Display for Cents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", abs / 100, abs % 100)
    }
}
// ANCHOR_END: money

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_and_display() {
        let price = Cents(1999);
        let total = price * 3 - Cents(500);
        assert_eq!(total, Cents(5497));
        assert_eq!(total.to_string(), "54.97");
        assert_eq!((-Cents(5)).to_string(), "-0.05");
        assert_eq!(Cents(i64::MIN).to_string(), "-92233720368547758.08");
        let mut acc = Cents::default();
        acc += Cents(1);
        assert_eq!(acc, Cents(1));
    }

    #[test]
    fn sum_owned_and_borrowed() {
        let items = [Cents(100), Cents(250), Cents(-50)];
        assert_eq!(items.iter().sum::<Cents>(), Cents(300));
        assert_eq!(items.into_iter().sum::<Cents>(), Cents(300));
    }

    #[test]
    #[should_panic(expected = "money overflow")]
    fn overflow_is_loud_even_in_release() {
        let _ = Cents(i64::MAX) + Cents(1);
    }
}
