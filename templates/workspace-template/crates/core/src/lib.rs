//! Core domain logic. Depends on nothing but `thiserror`; every other crate depends on it.

/// A temperature reading in tenths of a degree Celsius.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reading(i32);

/// Invalid input.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Not a number with at most one decimal.
    #[error("invalid reading {0:?}")]
    Invalid(String),
    /// Below absolute zero.
    #[error("{0} is below absolute zero")]
    BelowAbsoluteZero(String),
}

impl Reading {
    /// Parses `"21.5"`-style input.
    ///
    /// # Errors
    /// [`ParseError`] for malformed or physically impossible values.
    pub fn parse(s: &str) -> Result<Self, ParseError> {
        let s = s.trim();
        let (int, frac) = s.split_once('.').unwrap_or((s, "0"));
        let invalid = || ParseError::Invalid(s.to_owned());
        if frac.len() != 1 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let whole: i32 = int.parse().map_err(|_| invalid())?;
        let tenth = i32::from(frac.as_bytes()[0] - b'0');
        let neg = int.starts_with('-');
        let tenths = whole
            .checked_mul(10)
            .and_then(|w| {
                if neg {
                    w.checked_sub(tenth)
                } else {
                    w.checked_add(tenth)
                }
            })
            .ok_or_else(invalid)?;
        if tenths < -2731 {
            return Err(ParseError::BelowAbsoluteZero(s.to_owned()));
        }
        Ok(Self(tenths))
    }

    /// Tenths of a degree.
    #[must_use]
    pub fn tenths(self) -> i32 {
        self.0
    }
}

/// Summary statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Minimum.
    pub min: Reading,
    /// Maximum.
    pub max: Reading,
    /// Mean in tenths, rounded toward zero.
    pub mean_tenths: i32,
}

/// Summarizes readings; `None` when empty.
#[must_use]
pub fn summarize(readings: &[Reading]) -> Option<Summary> {
    let min = *readings.iter().min()?;
    let max = *readings.iter().max()?;
    let sum: i64 = readings.iter().map(|r| i64::from(r.0)).sum();
    let n = i64::try_from(readings.len()).ok()?;
    let mean_tenths = i32::try_from(sum / n).ok()?;
    Some(Summary {
        min,
        max,
        mean_tenths,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        assert_eq!(Reading::parse("21.5").map(Reading::tenths), Ok(215));
        assert_eq!(Reading::parse("-0.5").map(Reading::tenths), Ok(-5));
        assert_eq!(Reading::parse("7").map(Reading::tenths), Ok(70));
        assert!(Reading::parse("1.25").is_err());
        assert!(matches!(
            Reading::parse("-300"),
            Err(ParseError::BelowAbsoluteZero(_))
        ));
    }

    #[test]
    fn summary() {
        let r: Vec<Reading> = ["1.0", "3.0", "-1.0"]
            .iter()
            .map(|s| Reading::parse(s).expect("valid"))
            .collect();
        let s = summarize(&r).expect("non-empty");
        assert_eq!(
            (s.min.tenths(), s.max.tenths(), s.mean_tenths),
            (-10, 30, 10)
        );
        assert_eq!(summarize(&[]), None);
    }
}
