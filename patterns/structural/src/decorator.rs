//! # Decorator
//!
//! **Problem.** Add behaviour (logging, metrics, retries, caching) around an
//! object without changing it, and stack several such additions.
//!
//! **Rust idiom.** A generic wrapper `Wrapper<T: Trait>` that implements
//! `Trait` itself by delegating to `T`. Generics give static dispatch with
//! no allocation; `Box<dyn Trait>` inside works when the stack is decided at
//! runtime. This is exactly how `tower::Layer`, `BufReader<R: Read>` and
//! iterator adapters work.
//!
//! **Drawback.** Long generic types in error messages
//! (`Counted<Logged<Clamped<Thermometer>>>`).

use std::cell::{Cell, RefCell};

/// The component interface.
pub trait Sensor {
    /// Current reading.
    fn read(&self) -> f64;
}

/// A concrete component returning scripted readings.
#[derive(Debug)]
pub struct Scripted {
    values: Vec<f64>,
    next: Cell<usize>,
}

impl Scripted {
    /// Returns `values` in order, then repeats the last one.
    #[must_use]
    pub fn new(values: Vec<f64>) -> Self {
        assert!(!values.is_empty(), "need at least one value");
        Self {
            values,
            next: Cell::new(0),
        }
    }
}

impl Sensor for Scripted {
    fn read(&self) -> f64 {
        let i = self.next.get().min(self.values.len() - 1);
        self.next.set(i + 1);
        self.values[i]
    }
}

/// Decorator: clamps readings into a range.
#[derive(Debug)]
pub struct Clamped<S> {
    inner: S,
    lo: f64,
    hi: f64,
}

impl<S: Sensor> Clamped<S> {
    /// Wraps `inner`.
    pub fn new(inner: S, lo: f64, hi: f64) -> Self {
        Self { inner, lo, hi }
    }
}

impl<S: Sensor> Sensor for Clamped<S> {
    fn read(&self) -> f64 {
        self.inner.read().clamp(self.lo, self.hi)
    }
}

/// Decorator: records every reading (as a stand-in for logging or metrics).
#[derive(Debug)]
pub struct Recorded<S> {
    inner: S,
    /// Readings seen, in order.
    pub log: RefCell<Vec<f64>>,
}

impl<S: Sensor> Recorded<S> {
    /// Wraps `inner`.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            log: RefCell::new(Vec::new()),
        }
    }
}

impl<S: Sensor> Sensor for Recorded<S> {
    fn read(&self) -> f64 {
        let v = self.inner.read();
        self.log.borrow_mut().push(v);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorators_stack_and_order_matters() {
        // Record *after* clamping.
        let s = Recorded::new(Clamped::new(
            Scripted::new(vec![-5.0, 20.0, 99.0]),
            0.0,
            50.0,
        ));
        let readings: Vec<f64> = (0..3).map(|_| s.read()).collect();
        assert_eq!(readings, [0.0, 20.0, 50.0]);
        assert_eq!(*s.log.borrow(), [0.0, 20.0, 50.0]);

        // Record *before* clamping: the log sees raw values.
        let raw = Clamped::new(Recorded::new(Scripted::new(vec![-5.0, 99.0])), 0.0, 50.0);
        assert_eq!((raw.read(), raw.read()), (0.0, 50.0));
        assert_eq!(*raw.inner.log.borrow(), [-5.0, 99.0]);
    }

    #[test]
    fn works_through_dyn_too() {
        let s: Box<dyn Sensor> = Box::new(Clamped::new(Scripted::new(vec![7.0]), 0.0, 5.0));
        assert_eq!(s.read(), 5.0);
    }
}
