//! Structs, enums, methods, associated functions and pattern matching.

// ANCHOR: struct
/// A struct groups named fields. Fields are private to the module unless
/// marked `pub`, which lets the type enforce its own invariants.
#[derive(Debug, Clone, PartialEq)]
pub struct Rectangle {
    width: f64,
    height: f64,
}

impl Rectangle {
    /// Associated function (no `self`): the conventional constructor.
    /// Returns `None` for non-finite or non-positive sides, so every
    /// `Rectangle` that exists is valid.
    #[must_use]
    pub fn new(width: f64, height: f64) -> Option<Self> {
        let valid = |v: f64| v.is_finite() && v > 0.0;
        (valid(width) && valid(height)).then_some(Self { width, height })
    }

    /// Method borrowing `self` immutably.
    #[must_use]
    pub fn area(&self) -> f64 {
        self.width * self.height
    }

    /// Method borrowing `self` mutably.
    pub fn scale(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.width *= factor;
            self.height *= factor;
        }
    }

    /// Method consuming `self`: the old value can no longer be used.
    #[must_use]
    pub fn into_square(self) -> Self {
        let side = self.width.max(self.height);
        Self {
            width: side,
            height: side,
        }
    }
}
// ANCHOR_END: struct

// ANCHOR: enum
/// Enums are *sum types*: a value is exactly one of the variants, and each
/// variant can carry different data.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A circle given by its radius.
    Circle {
        /// Radius; expected to be finite and positive.
        radius: f64,
    },
    /// A rectangle.
    Rect(Rectangle),
    /// A triangle given by its three side lengths.
    Triangle(f64, f64, f64),
}

impl Shape {
    /// Exhaustive `match`: adding a variant forces this function to be updated.
    #[must_use]
    pub fn area(&self) -> f64 {
        match self {
            Shape::Circle { radius } => std::f64::consts::PI * radius * radius,
            Shape::Rect(r) => r.area(),
            Shape::Triangle(a, b, c) => {
                // Heron's formula
                let s = (a + b + c) / 2.0;
                (s * (s - a) * (s - b) * (s - c)).sqrt()
            }
        }
    }
}
// ANCHOR_END: enum

// ANCHOR: option_patterns
/// Destructuring patterns: tuples, nested enums, `if let` and `let ... else`.
#[must_use]
pub fn describe(point: Option<(i32, i32)>) -> String {
    let Some((x, y)) = point else {
        return "no point".to_owned();
    };
    match (x, y) {
        (0, 0) => "origin".to_owned(),
        (0, _) | (_, 0) => "on an axis".to_owned(),
        (x, y) if x == y => "on the diagonal".to_owned(),
        _ => format!("at ({x}, {y})"),
    }
}
// ANCHOR_END: option_patterns

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_rejects_invalid_sides() {
        assert!(Rectangle::new(0.0, 1.0).is_none());
        assert!(Rectangle::new(f64::NAN, 1.0).is_none());
        assert!(Rectangle::new(-1.0, 1.0).is_none());
        assert!(Rectangle::new(2.0, 3.0).is_some());
    }

    #[test]
    fn methods_borrow_and_consume() {
        let mut r = Rectangle::new(2.0, 3.0).unwrap();
        assert!((r.area() - 6.0).abs() < f64::EPSILON);
        r.scale(2.0);
        assert!((r.area() - 24.0).abs() < f64::EPSILON);
        let sq = r.into_square();
        assert!((sq.area() - 36.0).abs() < f64::EPSILON);
    }

    #[test]
    fn shape_areas() {
        let tri = Shape::Triangle(3.0, 4.0, 5.0);
        assert!((tri.area() - 6.0).abs() < 1e-9);
        let c = Shape::Circle { radius: 1.0 };
        assert!((c.area() - std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn patterns() {
        assert_eq!(describe(None), "no point");
        assert_eq!(describe(Some((0, 0))), "origin");
        assert_eq!(describe(Some((0, 4))), "on an axis");
        assert_eq!(describe(Some((3, 3))), "on the diagonal");
        assert_eq!(describe(Some((1, 2))), "at (1, 2)");
    }
}
