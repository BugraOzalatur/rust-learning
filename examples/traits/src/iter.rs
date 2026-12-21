//! Implementing `Iterator` *well*: accurate `size_hint`, and the extra traits
//! (`ExactSizeIterator`, `DoubleEndedIterator`, `FusedIterator`) that make
//! adapters such as `rev()`, `len()` and `collect()` work better.

use std::iter::FusedIterator;

// ANCHOR: steps
/// Arithmetic progression `start, start + step, ...` strictly below `end`.
/// Like `(start..end).step_by(step)`, implemented by hand for teaching.
#[derive(Debug, Clone)]
pub struct Steps {
    next: u64,
    remaining: usize,
    step: u64,
}

impl Steps {
    /// # Panics
    /// If `step == 0` (an infinite iterator of one value is almost always a bug).
    #[must_use]
    pub fn new(start: u64, end: u64, step: u64) -> Self {
        assert!(step > 0, "step must be non-zero");
        let span = end.saturating_sub(start);
        let remaining =
            usize::try_from(span.div_ceil(step)).expect("fits in usize on 64-bit targets");
        Self {
            next: start,
            remaining,
            step,
        }
    }

    fn nth_value(&self, i: usize) -> u64 {
        self.next + self.step * i as u64
    }
}

impl Iterator for Steps {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.remaining == 0 {
            return None;
        }
        let v = self.next;
        self.remaining -= 1;
        // Avoid overflow after the last element: only advance if more remain.
        if self.remaining > 0 {
            self.next += self.step;
        }
        Some(v)
    }

    // Accurate bounds let `collect` allocate once (see docs/04 allocations).
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }

    // Overriding `nth` makes `skip(n)` O(1) instead of O(n).
    fn nth(&mut self, n: usize) -> Option<u64> {
        if n >= self.remaining {
            self.remaining = 0;
            return None;
        }
        self.next = self.nth_value(n);
        self.remaining -= n;
        self.next()
    }
}

/// `len()` comes for free once `size_hint` is exact.
impl ExactSizeIterator for Steps {}

impl DoubleEndedIterator for Steps {
    fn next_back(&mut self) -> Option<u64> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        Some(self.nth_value(self.remaining))
    }
}

/// Promise: once `None`, always `None`. Lets `.fuse()` be free.
impl FusedIterator for Steps {}
// ANCHOR_END: steps

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(start: u64, end: u64, step: u64) -> Vec<u64> {
        (start..end)
            .step_by(usize::try_from(step).expect("small"))
            .collect()
    }

    #[test]
    fn matches_std_step_by_for_many_inputs() {
        for start in 0..12 {
            for end in 0..12 {
                for step in 1..5 {
                    let it = Steps::new(start, end, step);
                    let expected = reference(start, end, step);
                    assert_eq!(it.len(), expected.len());
                    assert_eq!(it.clone().collect::<Vec<_>>(), expected);
                    let mut rev = expected.clone();
                    rev.reverse();
                    assert_eq!(it.clone().rev().collect::<Vec<_>>(), rev);
                    for n in 0..6 {
                        assert_eq!(
                            it.clone().nth(n),
                            expected.get(n).copied(),
                            "{start} {end} {step} nth({n})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn mixed_front_and_back_iteration() {
        let mut it = Steps::new(0, 10, 2); // 0 2 4 6 8
        assert_eq!(it.next(), Some(0));
        assert_eq!(it.next_back(), Some(8));
        assert_eq!(it.len(), 3);
        assert_eq!(it.collect::<Vec<_>>(), [2, 4, 6]);
    }

    #[test]
    fn fused_and_no_overflow_at_the_top() {
        let mut it = Steps::new(u64::MAX - 3, u64::MAX, 2); // MAX-3, MAX-1
        assert_eq!(it.next(), Some(u64::MAX - 3));
        assert_eq!(it.next(), Some(u64::MAX - 1));
        assert_eq!(it.next(), None);
        assert_eq!(it.next(), None);
    }
}
