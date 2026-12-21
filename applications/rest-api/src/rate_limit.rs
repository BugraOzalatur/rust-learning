//! Per-client token buckets with a bounded table.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// Token bucket per IP: `capacity` burst, refilled at `per_sec`.
#[derive(Debug)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<IpAddr, Bucket>>, // never held across .await
    capacity: f64,
    per_sec: f64,
    max_clients: usize,
}

impl RateLimiter {
    /// A limiter tracking at most `max_clients` addresses.
    #[must_use]
    pub fn new(capacity: f64, per_sec: f64, max_clients: usize) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            capacity: capacity.max(1.0),
            per_sec: per_sec.max(f64::MIN_POSITIVE),
            max_clients,
        }
    }

    /// Takes a token for `ip` at `now`. `Err(seconds)` says when the next token is available.
    ///
    /// # Errors
    /// Seconds to wait (at least 1).
    pub fn check(&self, ip: IpAddr, now: Instant) -> Result<(), u64> {
        let mut map = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        if !map.contains_key(&ip) && map.len() >= self.max_clients {
            // Bounded memory: forget clients whose bucket has refilled (idle ones). If every
            // tracked client is active, refuse new ones rather than grow without limit.
            let (cap, rate) = (self.capacity, self.per_sec);
            map.retain(|_, b| b.tokens + now.duration_since(b.updated).as_secs_f64() * rate < cap);
            if map.len() >= self.max_clients {
                return Err(1);
            }
        }
        let b = map.entry(ip).or_insert(Bucket {
            tokens: self.capacity,
            updated: now,
        });
        b.tokens = (b.tokens + now.duration_since(b.updated).as_secs_f64() * self.per_sec)
            .min(self.capacity);
        b.updated = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "small positive wait"
            )]
            let wait = ((1.0 - b.tokens) / self.per_sec).ceil() as u64;
            Err(wait.max(1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn bucket_refills_and_reports_wait() {
        let l = RateLimiter::new(2.0, 0.5, 10);
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let t0 = Instant::now();
        assert!(l.check(ip, t0).is_ok());
        assert!(l.check(ip, t0).is_ok());
        assert_eq!(l.check(ip, t0), Err(2), "0.5 tokens/s: 2 s until the next");
        assert!(l.check(ip, t0 + Duration::from_secs(2)).is_ok());
        assert!(
            l.check("192.0.2.2".parse().unwrap(), t0).is_ok(),
            "clients are independent"
        );
    }

    #[test]
    fn table_is_bounded() {
        let l = RateLimiter::new(1.0, 1.0, 2);
        let t0 = Instant::now();
        assert!(l.check("192.0.2.1".parse().unwrap(), t0).is_ok());
        assert!(l.check("192.0.2.2".parse().unwrap(), t0).is_ok());
        assert_eq!(
            l.check("192.0.2.3".parse().unwrap(), t0),
            Err(1),
            "both tracked clients are active"
        );
        // After a second both buckets are full again (idle) and can be forgotten.
        assert!(
            l.check("192.0.2.3".parse().unwrap(), t0 + Duration::from_secs(1))
                .is_ok()
        );
    }
}
