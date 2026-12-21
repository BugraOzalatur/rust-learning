//! Retry with exponential backoff, full jitter and a budget.

use std::future::Future;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

// ANCHOR: policy
/// Retry configuration.
///
/// The delay before retry `n` (counting from 0) is a random value in
/// `[0, min(max_delay, base_delay · 2ⁿ)]`. This is "full jitter", as
/// described in the AWS Architecture Blog post "Exponential Backoff And
/// Jitter" (2015). Jitter spreads retries from many clients apart, so a
/// recovering service is not hit by synchronized waves (thundering herd).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total attempts including the first (1 = no retries).
    pub max_attempts: u32,
    /// Initial backoff ceiling.
    pub base_delay: Duration,
    /// Upper bound for any single backoff.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(5),
        }
    }
}

impl RetryPolicy {
    /// The backoff ceiling before retry number `retry` (0-based), without jitter.
    #[must_use]
    pub fn ceiling(&self, retry: u32) -> Duration {
        let factor = 2u32.saturating_pow(retry); // saturates instead of overflowing
        self.base_delay.saturating_mul(factor).min(self.max_delay)
    }

    /// Full-jitter delay: `random(0..=ceiling)`. `random` maps a seed to a `u64`.
    #[must_use]
    pub fn delay(&self, retry: u32, random: u64) -> Duration {
        let ceiling = u64::try_from(self.ceiling(retry).as_nanos()).unwrap_or(u64::MAX);
        Duration::from_nanos(if ceiling == 0 {
            0
        } else {
            random % (ceiling + 1)
        })
    }
}
// ANCHOR_END: policy

/// Non-cryptographic random `u64` from std only: `RandomState` is seeded with
/// per-process random keys, and each instance perturbs them. Good enough for
/// jitter; **never** use it for security (use `rand`/`getrandom` for that).
#[must_use]
pub fn jitter_seed() -> u64 {
    RandomState::new().hash_one(0u8)
}

// ANCHOR: retry
/// Final outcome of a retried operation that never succeeded.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RetryError<E: std::error::Error + 'static> {
    /// The error was classified as permanent; no further attempts were made.
    #[error("permanent failure after {attempts} attempt(s)")]
    Permanent {
        /// Attempts made.
        attempts: u32,
        /// The last error.
        #[source]
        source: E,
    },
    /// Every attempt failed with a retryable error.
    #[error("gave up after {attempts} attempt(s)")]
    Exhausted {
        /// Attempts made.
        attempts: u32,
        /// The last error.
        #[source]
        source: E,
    },
}

/// Calls `op` until it succeeds, a permanent error occurs, or the budget is spent.
///
/// * `is_retryable` decides per error. Retry only failures that may be
///   transient (timeouts, 503, connection reset), and only when the operation
///   is **idempotent** or carries an idempotency key.
/// * `random` supplies jitter. Pass `jitter_seed` in production and a fixed
///   function in tests.
///
/// # Errors
/// [`RetryError::Permanent`] or [`RetryError::Exhausted`], with the last error as `source()`.
pub async fn retry<T, E, Op, Fut>(
    policy: RetryPolicy,
    mut op: Op,
    is_retryable: impl Fn(&E) -> bool,
    mut random: impl FnMut() -> u64,
) -> Result<T, RetryError<E>>
where
    E: std::error::Error + 'static,
    Op: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let max = policy.max_attempts.max(1);
    let mut attempt = 0;
    loop {
        attempt += 1;
        match op(attempt).await {
            Ok(v) => return Ok(v),
            Err(e) if !is_retryable(&e) => {
                return Err(RetryError::Permanent {
                    attempts: attempt,
                    source: e,
                });
            }
            Err(e) if attempt >= max => {
                return Err(RetryError::Exhausted {
                    attempts: attempt,
                    source: e,
                });
            }
            Err(_) => tokio::time::sleep(policy.delay(attempt - 1, random())).await,
        }
    }
}
// ANCHOR_END: retry

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Debug, PartialEq, Eq, thiserror::Error)]
    enum Flaky {
        #[error("unavailable")]
        Unavailable,
        #[error("bad request")]
        BadRequest,
    }

    #[test]
    fn ceiling_doubles_and_caps_without_overflow() {
        let p = RetryPolicy {
            max_attempts: 10,
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(1),
        };
        assert_eq!(p.ceiling(0), Duration::from_millis(100));
        assert_eq!(p.ceiling(3), Duration::from_millis(800));
        assert_eq!(p.ceiling(4), Duration::from_secs(1));
        assert_eq!(p.ceiling(1000), Duration::from_secs(1));
    }

    #[test]
    fn jittered_delay_stays_within_ceiling() {
        let p = RetryPolicy::default();
        for retry in 0..8 {
            for _ in 0..200 {
                assert!(p.delay(retry, jitter_seed()) <= p.ceiling(retry));
            }
        }
        assert_eq!(p.delay(0, 0), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn succeeds_after_transient_failures_with_bounded_total_wait() {
        let start = tokio::time::Instant::now();
        let out = retry(
            RetryPolicy::default(),
            |attempt| async move {
                if attempt < 3 {
                    Err(Flaky::Unavailable)
                } else {
                    Ok(attempt)
                }
            },
            |e| *e == Flaky::Unavailable,
            || u64::MAX, // worst-case jitter → waits the full ceilings: 100 ms + 200 ms
        )
        .await;
        assert_eq!(out, Ok(3));
        assert!(start.elapsed() <= Duration::from_millis(300));
    }

    #[tokio::test(start_paused = true)]
    async fn permanent_errors_are_not_retried() {
        let calls = Cell::new(0);
        let out: Result<(), _> = retry(
            RetryPolicy::default(),
            |_| {
                calls.set(calls.get() + 1);
                async { Err(Flaky::BadRequest) }
            },
            |e| *e == Flaky::Unavailable,
            jitter_seed,
        )
        .await;
        assert_eq!(
            out,
            Err(RetryError::Permanent {
                attempts: 1,
                source: Flaky::BadRequest
            })
        );
        assert_eq!(calls.get(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn budget_is_respected() {
        let out: Result<(), _> = retry(
            RetryPolicy {
                max_attempts: 3,
                ..RetryPolicy::default()
            },
            |_| async { Err(Flaky::Unavailable) },
            |_| true,
            jitter_seed,
        )
        .await;
        assert_eq!(
            out,
            Err(RetryError::Exhausted {
                attempts: 3,
                source: Flaky::Unavailable
            })
        );
    }
}
