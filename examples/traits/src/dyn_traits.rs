//! Trait objects in practice: generic methods on dyn-compatible traits,
//! trait upcasting, and downcasting with `Any`.

use std::any::Any;
use std::fmt::Debug;

// ANCHOR: dyn_compat
/// Something that can be described.
pub trait Describe {
    /// One-line description.
    fn describe(&self) -> String;
}

/// A shape. `Shape: Describe` (supertrait), so every shape can be described.
pub trait Shape: Describe + Debug {
    /// Area.
    fn area(&self) -> f64;

    /// A generic method would make the trait not dyn-compatible...
    /// ...unless it is excluded from the vtable with `where Self: Sized`.
    /// It can then be called on concrete types, but not through `dyn Shape`.
    fn area_as<T: From<f64>>(&self) -> T
    where
        Self: Sized,
    {
        T::from(self.area())
    }

    /// For downcasting: `&dyn Any` from `&dyn Shape`. (With trait upcasting,
    /// `Shape: Any` would also work; this explicit method works on older compilers too.)
    fn as_any(&self) -> &dyn Any;
}
// ANCHOR_END: dyn_compat

/// A circle.
#[derive(Debug, Clone, PartialEq)]
pub struct Circle {
    /// Radius.
    pub r: f64,
}

/// A rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Describe for Circle {
    fn describe(&self) -> String {
        format!("circle r={}", self.r)
    }
}

impl Describe for Rect {
    fn describe(&self) -> String {
        format!("rect {}x{}", self.w, self.h)
    }
}

impl Shape for Circle {
    fn area(&self) -> f64 {
        std::f64::consts::PI * self.r * self.r
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Shape for Rect {
    fn area(&self) -> f64 {
        self.w * self.h
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

// ANCHOR: upcast
/// Trait upcasting (stable since Rust 1.86): a `&dyn Shape` coerces to `&dyn Describe`
/// because `Describe` is a supertrait.
pub fn descriptions(shapes: &[Box<dyn Shape>]) -> Vec<String> {
    shapes
        .iter()
        .map(|s| {
            let d: &dyn Describe = s.as_ref(); // upcast coercion
            d.describe()
        })
        .collect()
}

/// Downcasting: recover the concrete type. Needing this often is a sign that an
/// enum would model the domain better.
pub fn total_circle_radius(shapes: &[Box<dyn Shape>]) -> f64 {
    shapes
        .iter()
        .filter_map(|s| s.as_any().downcast_ref::<Circle>())
        .map(|c| c.r)
        .sum()
}
// ANCHOR_END: upcast

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes() -> Vec<Box<dyn Shape>> {
        vec![
            Box::new(Circle { r: 1.0 }),
            Box::new(Rect { w: 2.0, h: 3.0 }),
            Box::new(Circle { r: 0.5 }),
        ]
    }

    #[test]
    fn dyn_dispatch_upcast_and_downcast() {
        let s = shapes();
        assert_eq!(descriptions(&s), ["circle r=1", "rect 2x3", "circle r=0.5"]);
        assert!((total_circle_radius(&s) - 1.5).abs() < 1e-12);
        let total: f64 = s.iter().map(|x| x.area()).sum();
        assert!((total - (std::f64::consts::PI * 1.25 + 6.0)).abs() < 1e-12);
    }

    #[test]
    fn sized_only_generic_method_on_concrete_type() {
        let a: f64 = Rect { w: 2.0, h: 2.0 }.area_as();
        assert!((a - 4.0).abs() < f64::EPSILON);
    }
}
