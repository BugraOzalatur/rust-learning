//! Token-bucket rate limiting.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

// ANCHOR: bucket
/// A token bucket: holds up to `capacity` tokens and refills at
/// `per_second` tokens per second. Each operation takes one token.
/// `capacity` sets the allowed burst; `per_second` sets the sustained rate.
///
/// The state sits behind a **`std::sync::Mutex`**, not an async mutex: the
/// lock is held only for a few arithmetic operations and **never across an
/// `.await`**. That is cheaper and keeps the future `Send`.
#[derive(Debug)]
pub struct TokenBucket {
    capacity: f64,
    per_second: f64,
    state: Mutex<BucketState>,
}

#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

impl TokenBucket {
    /// A bucket that starts full.
    ///
    /// # Panics
    /// If `per_second` is not a positive finite number, or `capacity` is zero.
    #[must_use]
    pub fn new(capacity: u32, per_second: f64) -> Self {
        assert!(capacity > 0, "capacity must be > 0");
        assert!(
            per_second.is_finite() && per_second > 0.0,
            "rate must be positive"
        );
        Self {
            capacity: f64::from(capacity),
            per_second,
            state: Mutex::new(BucketState {
                tokens: f64::from(capacity),
                last_refill: Instant::now(),
            }),
        }
    }

    /// Takes a token if one is available, otherwise returns how long to wait.
    fn try_take(&self) -> Result<(), Duration> {
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let elapsed = now.duration_since(st.last_refill).as_secs_f64();
        st.tokens = (st.tokens + elapsed * self.per_second).min(self.capacity);
        st.last_refill = now;
        if st.tokens >= 1.0 {
            st.tokens -= 1.0;
            Ok(())
        } else {
            Err(Duration::from_secs_f64((1.0 - st.tokens) / self.per_second))
        }
    }

    /// Non-blocking: `true` if a token was taken. Use this to reject (HTTP 429) instead of waiting.
    pub fn try_acquire(&self) -> bool {
        self.try_take().is_ok()
    }

    /// Waits until a token is available. The lock is released before sleeping.
    pub async fn acquire(&self) {
        while let Err(wait) = self.try_take() {
            tokio::time::sleep(wait).await;
        }
    }
}
// ANCHOR_END: bucket

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn burst_then_sustained_rate() {
        let bucket = TokenBucket::new(5, 10.0); // burst 5, then 10/s
        let start = Instant::now();
        for _ in 0..25 {
            bucket.acquire().await;
        }
        // 5 immediately, then 20 more at 10/s = 2 s.
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(1990), "{elapsed:?}");
        assert!(elapsed <= Duration::from_millis(2010), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn try_acquire_rejects_when_empty_and_refills() {
        let bucket = TokenBucket::new(2, 1.0);
        assert!(bucket.try_acquire());
        assert!(bucket.try_acquire());
        assert!(!bucket.try_acquire());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(bucket.try_acquire());
        assert!(!bucket.try_acquire());
    }

    #[tokio::test(start_paused = true)]
    async fn refill_never_exceeds_capacity() {
        let bucket = TokenBucket::new(3, 100.0);
        tokio::time::advance(Duration::from_secs(60)).await;
        let granted = (0..10).filter(|_| bucket.try_acquire()).count();
        assert_eq!(granted, 3);
    }
}
