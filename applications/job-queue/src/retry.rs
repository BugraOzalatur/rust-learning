//! Retry delays: capped exponential backoff with full jitter.

use std::hash::BuildHasher;
use std::time::Duration;

/// `delay(n) = random(0 ..= min(max, base · 2^(n−1)))` for the n-th failed attempt.
///
/// Full jitter spreads retries of jobs that failed together (a dependency outage), so they don't
/// return in synchronized waves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Cap of the first retry's delay.
    pub base: Duration,
    /// Cap of any delay.
    pub max: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            base: Duration::from_secs(1),
            max: Duration::from_secs(300),
        }
    }
}

impl RetryPolicy {
    /// The upper bound of the delay after failed attempt `attempt` (1-based).
    #[must_use]
    pub fn cap(&self, attempt: u32) -> Duration {
        let shift = attempt.saturating_sub(1).min(31);
        self.base.saturating_mul(1u32 << shift).min(self.max)
    }

    /// A delay in `0..=cap(attempt)`, uniformly chosen by `random`.
    #[must_use]
    pub fn delay_with(&self, attempt: u32, random: u64) -> Duration {
        let cap_ms = u64::try_from(self.cap(attempt).as_millis()).unwrap_or(u64::MAX);
        Duration::from_millis(random % cap_ms.saturating_add(1))
    }

    /// A delay with process-local randomness (`RandomState` keys are random per process).
    #[must_use]
    pub fn delay(&self, attempt: u32, job: uuid::Uuid) -> Duration {
        let random = std::collections::hash_map::RandomState::new().hash_one((job, attempt));
        self.delay_with(attempt, random)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_doubles_then_saturates() {
        let p = RetryPolicy {
            base: Duration::from_millis(100),
            max: Duration::from_secs(1),
        };
        let caps: Vec<u128> = (1..=6).map(|n| p.cap(n).as_millis()).collect();
        assert_eq!(caps, [100, 200, 400, 800, 1000, 1000]);
        // Huge attempt numbers neither overflow nor exceed the cap.
        assert_eq!(p.cap(u32::MAX), Duration::from_secs(1));
        assert_eq!(p.cap(0), Duration::from_millis(100));
    }

    #[test]
    fn delay_stays_within_the_cap() {
        let p = RetryPolicy {
            base: Duration::from_millis(50),
            max: Duration::from_secs(2),
        };
        for attempt in 1..10 {
            for r in [0, 1, 49, 50, 51, u64::MAX] {
                assert!(p.delay_with(attempt, r) <= p.cap(attempt));
            }
        }
        assert_eq!(p.delay_with(1, 0), Duration::ZERO);
        assert_eq!(p.delay_with(1, 50), Duration::from_millis(50));
        let id = uuid::Uuid::new_v4();
        assert!(p.delay(3, id) <= Duration::from_millis(200));
    }
}
