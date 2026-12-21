//! Fixed-memory histogram using the bit layout of `f64`.
//!
//! For a positive finite `f64`, the top 16 bits are sign (0), the 11 exponent bits and the
//! top 4 mantissa bits. Using `bits >> 48` as the bucket index gives 16 equal-width buckets per
//! power of two, and buckets sort the same way the values do. A value `v` in a bucket `[lo, hi)`
//! has `hi − lo ≤ lo / 16`, so reporting the midpoint is within **1/32 ≈ 3.1 %** of `v`.
//! Memory is bounded by the number of distinct buckets touched (at most a few hundred in practice,
//! 2¹⁵ in theory), independent of the sample count.

use std::collections::BTreeMap;

/// Log-linear histogram of non-negative values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Histogram {
    buckets: BTreeMap<u16, u64>,
    zeros: u64,
    count: u64,
    sum: f64,
    min: f64,
    max: f64,
}

fn bucket_of(v: f64) -> u16 {
    // Clippy sees that the shift leaves 16 bits, so this cast can't truncate.
    (v.to_bits() >> 48) as u16
}

fn bucket_mid(b: u16) -> f64 {
    let lo = f64::from_bits(u64::from(b) << 48);
    let hi = f64::from_bits((u64::from(b) + 1) << 48);
    lo + (hi - lo) / 2.0
}

impl Histogram {
    /// Records `v`. Negative and NaN values are rejected by the parser before reaching here;
    /// zero (and subnormals) go to a dedicated bucket.
    pub fn record(&mut self, v: f64) {
        debug_assert!(v >= 0.0 && v.is_finite());
        if self.count == 0 {
            (self.min, self.max) = (v, v);
        } else {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
        }
        self.count += 1;
        self.sum += v;
        if v < f64::MIN_POSITIVE {
            self.zeros += 1;
        } else {
            *self.buckets.entry(bucket_of(v)).or_insert(0) += 1;
        }
    }

    /// Samples recorded.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Sum of samples.
    #[must_use]
    pub fn sum(&self) -> f64 {
        self.sum
    }

    /// Estimated `q`-quantile (0 ≤ q ≤ 1) using the nearest-rank definition: the value at rank
    /// `ceil(q·n)`. Within ~3.1 % of the exact value; clamped to the observed min and max.
    #[must_use]
    pub fn quantile(&self, q: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rank in 1..=count"
        )]
        let rank = ((q.clamp(0.0, 1.0) * self.count as f64).ceil() as u64).max(1);
        // The extremes are tracked exactly: no bucket approximation needed.
        if rank == 1 || rank <= self.zeros {
            return Some(self.min);
        }
        if rank == self.count {
            return Some(self.max);
        }
        let mut seen = self.zeros;
        for (&b, &n) in &self.buckets {
            seen += n;
            if seen >= rank {
                return Some(bucket_mid(b).clamp(self.min, self.max));
            }
        }
        Some(self.max)
    }

    /// Distinct buckets in use (memory indicator).
    #[must_use]
    pub fn buckets(&self) -> usize {
        self.buckets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_are_ordered_and_bounded() {
        let mut prev = 0;
        for v in [1e-6, 0.5, 1.0, 1.06, 1.07, 2.0, 1000.0, 1e12] {
            let b = bucket_of(v);
            assert!(b >= prev);
            prev = b;
            let mid = bucket_mid(b);
            assert!((mid - v).abs() / v <= 1.0 / 32.0 + 1e-12, "{v}: mid {mid}");
        }
    }

    #[test]
    fn quantiles_and_edge_cases() {
        let mut h = Histogram::default();
        assert_eq!(h.quantile(0.5), None);
        for v in 1..=100 {
            h.record(f64::from(v));
        }
        let p50 = h.quantile(0.5).unwrap();
        assert!((p50 - 50.0).abs() / 50.0 <= 1.0 / 32.0, "{p50}");
        assert_eq!(h.quantile(1.0), Some(100.0), "clamped to max");
        assert_eq!(h.quantile(0.0), Some(1.0), "clamped to min");
        let mut z = Histogram::default();
        z.record(0.0);
        z.record(0.0);
        z.record(8.0);
        assert_eq!(z.quantile(0.5), Some(0.0));
        assert_eq!(z.quantile(0.99), Some(8.0));
    }
}
