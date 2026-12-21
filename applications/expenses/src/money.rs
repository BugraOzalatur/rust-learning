//! Money as an integer number of cents. Never `f64`: 0.1 + 0.2 != 0.3 in binary floating point.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

/// An amount in cents (a single implicit currency).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(i64);

/// Parse or arithmetic failure.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MoneyError {
    /// Not of the form `123`, `123.4` or `123.45`.
    #[error("invalid amount {0:?}: use digits with at most 2 decimals, e.g. 12.50")]
    Format(String),
    /// Exceeds the representable range.
    #[error("amount out of range")]
    Overflow,
}

impl Money {
    /// Zero.
    pub const ZERO: Self = Self(0);

    /// From cents.
    #[must_use]
    pub const fn from_cents(c: i64) -> Self {
        Self(c)
    }

    /// Cents.
    #[must_use]
    pub const fn cents(self) -> i64 {
        self.0
    }

    /// Checked addition.
    ///
    /// # Errors
    /// [`MoneyError::Overflow`].
    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        self.0
            .checked_add(other.0)
            .map(Self)
            .ok_or(MoneyError::Overflow)
    }
}

impl FromStr for Money {
    type Err = MoneyError;

    /// Parses `12`, `12.5`, `12.50`, `-3.10`. Rejects `1.234`, `1e3`, `.5`, `1,000`.
    fn from_str(s: &str) -> Result<Self, MoneyError> {
        let bad = || MoneyError::Format(s.to_owned());
        let (neg, body) = s.strip_prefix('-').map_or((false, s), |rest| (true, rest));
        let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || frac.len() > 2
            || !frac.bytes().all(|b| b.is_ascii_digit())
            || (body.contains('.') && frac.is_empty())
        {
            return Err(bad());
        }
        let whole: i64 = whole.parse().map_err(|_| MoneyError::Overflow)?;
        let frac: i64 = if frac.is_empty() {
            0
        } else {
            format!("{frac:0<2}").parse().map_err(|_| bad())?
        };
        let cents = whole
            .checked_mul(100)
            .and_then(|w| w.checked_add(frac))
            .ok_or(MoneyError::Overflow)?;
        Ok(Self(if neg { -cents } else { cents }))
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs(); // i64::MIN has no positive i64 counterpart
        let s = format!("{sign}{}.{:02}", abs / 100, abs % 100);
        f.pad(&s) // honours width/alignment like `{:>10}`
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display() {
        for (input, cents, shown) in [
            ("12", 1200, "12.00"),
            ("12.5", 1250, "12.50"),
            ("0.07", 7, "0.07"),
            ("-3.10", -310, "-3.10"),
        ] {
            let m: Money = input.parse().unwrap();
            assert_eq!(m.cents(), cents);
            assert_eq!(m.to_string(), shown);
        }
        for bad in ["", "1.234", "1e3", ".5", "5.", "1,000", "abc", "--1", "+1"] {
            assert!(bad.parse::<Money>().is_err(), "{bad:?} accepted");
        }
        assert_eq!(
            "99999999999999999999".parse::<Money>(),
            Err(MoneyError::Overflow)
        );
        assert_eq!(
            Money::from_cents(i64::MIN).to_string(),
            "-92233720368547758.08"
        );
        assert_eq!(format!("{:>8}", Money::from_cents(5)), "    0.05");
    }

    #[test]
    fn exact_arithmetic() {
        let a: Money = "0.10".parse().unwrap();
        let b: Money = "0.20".parse().unwrap();
        assert_eq!(a.checked_add(b), "0.30".parse());
        assert_eq!(
            Money::from_cents(i64::MAX).checked_add(Money::from_cents(1)),
            Err(MoneyError::Overflow)
        );
    }
}
