//! Static dispatch (generics, monomorphization) vs dynamic dispatch
//! (`dyn Trait`, vtables) vs enum dispatch.

// ANCHOR: trait_def
/// A pricing rule.
pub trait Discount {
    /// Price after the discount, in cents.
    fn apply(&self, cents: u64) -> u64;
}

/// Percentage off (0–100).
#[derive(Debug, Clone, Copy)]
pub struct Percent(pub u8);
/// Fixed amount off, in cents.
#[derive(Debug, Clone, Copy)]
pub struct Fixed(pub u64);

impl Discount for Percent {
    fn apply(&self, cents: u64) -> u64 {
        let pct = u64::from(self.0.min(100));
        cents - cents * pct / 100
    }
}

impl Discount for Fixed {
    fn apply(&self, cents: u64) -> u64 {
        cents.saturating_sub(self.0)
    }
}
// ANCHOR_END: trait_def

// ANCHOR: static_dispatch
/// Generic: the compiler emits one copy per concrete `D`, so calls can be
/// inlined. The price is code size, and one `Vec` can hold only one `D` type.
pub fn total_static<D: Discount>(discount: &D, prices: &[u64]) -> u64 {
    prices.iter().map(|&p| discount.apply(p)).sum()
}
// ANCHOR_END: static_dispatch

// ANCHOR: dynamic_dispatch
/// Trait objects: one compiled function and a heterogeneous list. Each call
/// goes through a vtable pointer, which usually prevents inlining.
#[must_use]
pub fn best_price(rules: &[Box<dyn Discount>], cents: u64) -> u64 {
    rules.iter().map(|r| r.apply(cents)).min().unwrap_or(cents)
}
// ANCHOR_END: dynamic_dispatch

// ANCHOR: enum_dispatch
/// Enum dispatch: a closed set of variants, no heap allocation and an
/// exhaustive `match`. It is often the simplest choice when you own every variant.
#[derive(Debug, Clone, Copy)]
pub enum Rule {
    /// See [`Percent`].
    Percent(Percent),
    /// See [`Fixed`].
    Fixed(Fixed),
}

impl Discount for Rule {
    fn apply(&self, cents: u64) -> u64 {
        match self {
            Rule::Percent(p) => p.apply(cents),
            Rule::Fixed(f) => f.apply(cents),
        }
    }
}
// ANCHOR_END: enum_dispatch

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_dispatch_styles_agree() {
        let prices = [1000, 2500];
        assert_eq!(total_static(&Percent(10), &prices), 900 + 2250);

        let rules: Vec<Box<dyn Discount>> = vec![Box::new(Percent(10)), Box::new(Fixed(300))];
        assert_eq!(best_price(&rules, 2000), 1700);
        assert_eq!(best_price(&[], 2000), 2000);

        let enum_rules = [Rule::Percent(Percent(10)), Rule::Fixed(Fixed(300))];
        let best = enum_rules.iter().map(|r| r.apply(2000)).min();
        assert_eq!(best, Some(1700));
    }

    #[test]
    fn edge_cases() {
        assert_eq!(Percent(150).apply(1000), 0, "clamped to 100%");
        assert_eq!(Fixed(5000).apply(1000), 0, "never negative");
    }

    #[test]
    fn trait_object_is_a_wide_pointer() {
        use std::mem::size_of;
        // Guaranteed: thin references are pointer-sized, and pointers to DSTs are at
        // least that big. Current rustc: `&dyn Trait` is (data ptr, vtable ptr) = 2 words.
        assert_eq!(size_of::<&Percent>(), size_of::<usize>());
        assert!(size_of::<&dyn Discount>() >= size_of::<&Percent>());
    }
}
