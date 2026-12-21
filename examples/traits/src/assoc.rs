//! Associated types vs generic parameters, and associated constants.

// ANCHOR: assoc_vs_generic
/// **Associated type**: each implementor has exactly *one* output type. Callers
/// write `T: Decode` and refer to `T::Output`, with no extra type parameter.
pub trait Decode {
    /// The decoded value.
    type Output;
    /// Error for malformed input.
    type Error;
    /// Format name, available without an instance (associated constant).
    const FORMAT: &'static str;

    /// Decodes one value.
    ///
    /// # Errors
    /// `Self::Error` on malformed input.
    fn decode(&self, input: &str) -> Result<Self::Output, Self::Error>;
}

/// **Generic parameter**: one type can implement the trait *many* times, once per `T`.
pub trait Scale<T> {
    /// Multiplies by `factor`.
    #[must_use]
    fn scale(&self, factor: T) -> Self;
}
// ANCHOR_END: assoc_vs_generic

/// Decodes comma-separated integers.
#[derive(Debug, Default)]
pub struct CsvInts;

impl Decode for CsvInts {
    type Output = Vec<i64>;
    type Error = std::num::ParseIntError;
    const FORMAT: &'static str = "csv-ints";

    fn decode(&self, input: &str) -> Result<Vec<i64>, Self::Error> {
        if input.trim().is_empty() {
            return Ok(Vec::new());
        }
        input.split(',').map(|s| s.trim().parse()).collect()
    }
}

/// Decodes `true` / `false`.
#[derive(Debug, Default)]
pub struct Bool;

impl Decode for Bool {
    type Output = bool;
    type Error = String;
    const FORMAT: &'static str = "bool";

    fn decode(&self, input: &str) -> Result<bool, String> {
        match input {
            "true" => Ok(true),
            "false" => Ok(false),
            other => Err(format!("not a bool: {other:?}")),
        }
    }
}

/// Generic code names the output through the trait: `D::Output`.
///
/// # Errors
/// Prefixes the decoder's error with its format name.
pub fn decode_all<D: Decode>(d: &D, inputs: &[&str]) -> Result<Vec<D::Output>, String>
where
    D::Error: std::fmt::Display,
{
    inputs
        .iter()
        .map(|i| d.decode(i).map_err(|e| format!("{}: {e}", D::FORMAT)))
        .collect()
}

/// A 2-D vector that can be scaled by both `f64` and `i32`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    /// x component.
    pub x: f64,
    /// y component.
    pub y: f64,
}

impl Scale<f64> for Vec2 {
    fn scale(&self, k: f64) -> Self {
        Self {
            x: self.x * k,
            y: self.y * k,
        }
    }
}

impl Scale<i32> for Vec2 {
    fn scale(&self, k: i32) -> Self {
        self.scale(f64::from(k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn associated_types_and_consts() {
        assert_eq!(CsvInts.decode("1, 2,3"), Ok(vec![1, 2, 3]));
        assert_eq!(decode_all(&Bool, &["true", "false"]), Ok(vec![true, false]));
        let err = decode_all(&CsvInts, &["1", "x"]).unwrap_err();
        assert!(err.starts_with("csv-ints: "), "{err}");
        assert_eq!(<Bool as Decode>::FORMAT, "bool");
    }

    #[test]
    fn multiple_impls_of_a_generic_trait() {
        let v = Vec2 { x: 1.0, y: 2.0 };
        assert_eq!(v.scale(2.0_f64), v.scale(2_i32)); // the argument type picks the impl
    }
}
