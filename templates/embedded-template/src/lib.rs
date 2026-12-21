//! Hardware-independent firmware logic: `#![no_std]`, no allocator, no HAL types.
//! Compiles for the MCU *and* runs under `cargo test` on the development machine.
#![no_std]

/// Integrating debouncer for a mechanical button sampled at a fixed rate.
/// The output changes only after the input has been stable for `threshold` samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Debouncer {
    count: u8,
    threshold: u8,
    state: bool,
}

/// A debounced edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Became pressed.
    Pressed,
    /// Became released.
    Released,
}

impl Debouncer {
    /// `threshold` samples of agreement are required (at 1 kHz sampling, 5–20 is typical).
    #[must_use]
    pub const fn new(threshold: u8) -> Self {
        Self {
            count: 0,
            threshold: if threshold == 0 { 1 } else { threshold },
            state: false,
        }
    }

    /// Feeds one raw sample; returns an edge when the debounced state changes.
    pub fn update(&mut self, raw: bool) -> Option<Edge> {
        if raw == self.state {
            self.count = 0;
            return None;
        }
        self.count += 1;
        if self.count < self.threshold {
            return None;
        }
        self.count = 0;
        self.state = raw;
        Some(if raw { Edge::Pressed } else { Edge::Released })
    }

    /// Current debounced state.
    #[must_use]
    pub const fn is_pressed(&self) -> bool {
        self.state
    }
}

/// Exponential moving average in fixed point (no FPU needed): `avg += (x - avg) / 2^shift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ema {
    acc: i32, // value << shift
    shift: u8,
    primed: bool,
}

impl Ema {
    /// Smoothing factor 1/2^`shift`, with `shift` in 0..=15.
    #[must_use]
    pub const fn new(shift: u8) -> Self {
        Self {
            acc: 0,
            shift: if shift > 15 { 15 } else { shift },
            primed: false,
        }
    }

    /// Adds a sample (e.g. a 12-bit ADC reading) and returns the smoothed value.
    pub fn update(&mut self, x: i16) -> i16 {
        let x = i32::from(x) << self.shift;
        if self.primed {
            self.acc += (x - self.acc) >> self.shift;
        } else {
            self.acc = x; // first sample initializes, avoiding a slow ramp from 0
            self.primed = true;
        }
        // In range: acc stays between the min and max sample, which fit in i16.
        (self.acc >> self.shift) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debouncer_ignores_bounces() {
        let mut d = Debouncer::new(3);
        let bouncy = [
            true, false, true, true, true, true, false, true, false, false, false,
        ];
        let edges: [Option<Edge>; 11] = core::array::from_fn(|i| d.update(bouncy[i]));
        assert_eq!(edges.iter().flatten().count(), 2);
        assert_eq!(edges[4], Some(Edge::Pressed));
        assert_eq!(edges[10], Some(Edge::Released));
        assert!(!d.is_pressed());
    }

    #[test]
    fn ema_converges_and_initializes_from_first_sample() {
        let mut e = Ema::new(2);
        assert_eq!(e.update(1000), 1000);
        let mut last = 0;
        for _ in 0..50 {
            last = e.update(2000);
        }
        assert!((1990..=2000).contains(&last), "{last}");
        let mut neg = Ema::new(3);
        neg.update(-100);
        assert!(neg.update(-200) < -100);
    }
}
