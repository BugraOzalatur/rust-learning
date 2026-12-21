//! # State
//!
//! **Problem.** Behaviour depends on the current state, and transitions are
//! driven by runtime events (network messages, user input).
//!
//! **Rust idiom.** An `enum` whose variants carry state-specific data, and a
//! `transition(self, event) -> Result<State, _>` that consumes the old state.
//! The `match` is exhaustive, so a forgotten case is a compile error. When
//! transitions are driven by *code paths* rather than data, use type-state
//! instead (`patterns/rust-specific/src/typestate.rs`).

use std::time::Duration;

/// Circuit breaker states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Breaker {
    /// Calls flow; counts consecutive failures.
    Closed {
        /// Consecutive failures so far.
        failures: u32,
    },
    /// Calls are rejected until `until` (a monotonic timestamp).
    Open {
        /// When to allow a trial call.
        until: Duration,
    },
    /// One trial call is allowed.
    HalfOpen,
}

/// Inputs to the state machine. Time is passed in, which keeps the machine deterministic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// A call succeeded.
    Success,
    /// A call failed.
    Failure,
    /// Time passed; `now` is the current monotonic time.
    Tick {
        /// Current time.
        now: Duration,
    },
}

/// Configuration.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Failures before opening.
    pub threshold: u32,
    /// How long to stay open.
    pub cool_down: Duration,
}

impl Breaker {
    /// Whether a call may be attempted now.
    #[must_use]
    pub fn allows_call(&self) -> bool {
        !matches!(self, Self::Open { .. })
    }

    /// Pure transition function: consumes the old state and returns the new one.
    #[must_use]
    pub fn on(self, signal: Signal, now: Duration, cfg: Config) -> Self {
        match (self, signal) {
            (Self::Closed { .. }, Signal::Success) | (Self::HalfOpen, Signal::Success) => {
                Self::Closed { failures: 0 }
            }
            (Self::Closed { failures }, Signal::Failure) if failures + 1 >= cfg.threshold => {
                Self::Open {
                    until: now + cfg.cool_down,
                }
            }
            (Self::Closed { failures }, Signal::Failure) => Self::Closed {
                failures: failures + 1,
            },
            (Self::HalfOpen, Signal::Failure) => Self::Open {
                until: now + cfg.cool_down,
            },
            (Self::Open { until }, Signal::Tick { now }) if now >= until => Self::HalfOpen,
            // Results reported while open (from calls started earlier) and early ticks change nothing.
            (s @ Self::Open { .. }, _) => s,
            (s, Signal::Tick { .. }) => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: Config = Config {
        threshold: 3,
        cool_down: Duration::from_secs(10),
    };

    #[test]
    fn full_cycle() {
        let t = Duration::from_secs;
        let mut b = Breaker::Closed { failures: 0 };
        for _ in 0..2 {
            b = b.on(Signal::Failure, t(0), CFG);
        }
        assert_eq!(b, Breaker::Closed { failures: 2 });
        b = b.on(Signal::Failure, t(1), CFG);
        assert_eq!(b, Breaker::Open { until: t(11) });
        assert!(!b.allows_call());
        b = b.on(Signal::Tick { now: t(5) }, t(5), CFG);
        assert!(!b.allows_call(), "still cooling down");
        b = b.on(Signal::Tick { now: t(11) }, t(11), CFG);
        assert_eq!(b, Breaker::HalfOpen);
        b = b.on(Signal::Failure, t(12), CFG);
        assert_eq!(b, Breaker::Open { until: t(22) }, "a failed trial re-opens");
        b = b
            .on(Signal::Tick { now: t(22) }, t(22), CFG)
            .on(Signal::Success, t(23), CFG);
        assert_eq!(b, Breaker::Closed { failures: 0 });
    }

    #[test]
    fn success_resets_failure_count() {
        let b = Breaker::Closed { failures: 2 }.on(Signal::Success, Duration::ZERO, CFG);
        assert_eq!(b, Breaker::Closed { failures: 0 });
    }
}
