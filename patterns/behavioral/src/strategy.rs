//! # Strategy
//!
//! **Problem.** Choose an algorithm at runtime or configuration time, without
//! `if`/`else` chains spread throughout the code.
//!
//! **Rust idiom, by how open the set is:**
//! - one-off behaviour → pass a **closure** (`impl Fn`);
//! - a closed set you own → an **enum** with a `match`;
//! - an open set that is fixed per instance → a **generic** `S: Strategy`;
//! - chosen at runtime from an open set → `Box<dyn Strategy>`.
//!
//! In Java this needs an interface and N classes. Here the closure version is
//! usually enough.

/// Closed set: an enum. Exhaustive and allocation-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// Toward negative infinity.
    Down,
    /// Half away from zero.
    HalfUp,
    /// Half to even ("banker's rounding").
    HalfEven,
}

impl Rounding {
    /// Rounds an amount in tenths of a cent to whole cents.
    #[must_use]
    pub fn apply(self, tenths: i64) -> i64 {
        let (q, r) = (tenths.div_euclid(10), tenths.rem_euclid(10));
        match self {
            Self::Down => q,
            Self::HalfUp if tenths >= 0 => q + i64::from(r >= 5),
            Self::HalfUp => q + i64::from(r > 5), // negative values: half away from zero
            Self::HalfEven => match r.cmp(&5) {
                std::cmp::Ordering::Less => q,
                std::cmp::Ordering::Greater => q + 1,
                std::cmp::Ordering::Equal => q + (q & 1), // round to the even neighbour
            },
        }
    }
}

/// Open set via a closure: callers bring any pricing rule.
pub fn total_with<F: Fn(u64) -> u64>(prices: &[u64], rule: F) -> u64 {
    prices.iter().map(|&p| rule(p)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_strategies() {
        assert_eq!(Rounding::Down.apply(125), 12);
        assert_eq!(Rounding::HalfUp.apply(125), 13);
        assert_eq!(Rounding::HalfEven.apply(125), 12);
        assert_eq!(Rounding::HalfEven.apply(135), 14);
        assert_eq!(Rounding::HalfUp.apply(-125), -13);
        assert_eq!(Rounding::Down.apply(-125), -13);
    }

    #[test]
    fn closure_strategies() {
        let prices = [1000, 2000];
        assert_eq!(total_with(&prices, |p| p), 3000);
        let discount = 10;
        assert_eq!(total_with(&prices, |p| p - p * discount / 100), 2700);
    }
}
