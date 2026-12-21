//! Unit conversion with dimension checking.
//!
//! Each unit is `base = value * scale + offset` for its [`Dimension`]. Offsets are only non-zero
//! for temperatures (affine scales); everything else is purely multiplicative. Converting between
//! dimensions (`km` → `kg`) is a typed error, not a silent nonsense number.
//!
//! ```
//! use unit_converter::convert_str;
//! let f = convert_str("100 C to F").unwrap().value;
//! assert!((f - 212.0).abs() < 1e-9); // floats: compare with a tolerance, never `==`
//! assert!(convert_str("1 km to kg").is_err());
//! ```

use std::fmt;
use thiserror::Error;

/// Physical dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    /// Base: metre.
    Length,
    /// Base: kilogram.
    Mass,
    /// Base: kelvin.
    Temperature,
    /// Base: byte.
    Data,
    /// Base: second.
    Time,
}

/// A unit definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    /// Accepted spellings (case-sensitive: `Mb` ≠ `MB` ≠ `mB`).
    pub names: &'static [&'static str],
    /// Dimension.
    pub dim: Dimension,
    /// Multiplier to the base unit.
    pub scale: f64,
    /// Added after scaling (temperatures only).
    pub offset: f64,
}

const fn lin(names: &'static [&'static str], dim: Dimension, scale: f64) -> Unit {
    Unit {
        names,
        dim,
        scale,
        offset: 0.0,
    }
}

use Dimension::{Data, Length, Mass, Temperature, Time};

/// All known units. Exact definitions: inch = 0.0254 m and pound = 0.453 592 37 kg
/// (international yard and pound, 1959); kB/MB = 10³/10⁶ B, KiB/MiB = 2¹⁰/2²⁰ B (IEC).
pub const UNITS: &[Unit] = &[
    lin(&["mm"], Length, 0.001),
    lin(&["cm"], Length, 0.01),
    lin(&["m"], Length, 1.0),
    lin(&["km"], Length, 1000.0),
    lin(&["in", "inch"], Length, 0.0254),
    lin(&["ft", "foot", "feet"], Length, 0.3048),
    lin(&["yd"], Length, 0.9144),
    lin(&["mi", "mile", "miles"], Length, 1609.344),
    lin(&["g"], Mass, 0.001),
    lin(&["kg"], Mass, 1.0),
    lin(&["t"], Mass, 1000.0),
    lin(&["oz"], Mass, 0.028_349_523_125),
    lin(&["lb", "lbs"], Mass, 0.453_592_37),
    Unit {
        names: &["K"],
        dim: Temperature,
        scale: 1.0,
        offset: 0.0,
    },
    Unit {
        names: &["C", "°C"],
        dim: Temperature,
        scale: 1.0,
        offset: 273.15,
    },
    Unit {
        names: &["F", "°F"],
        dim: Temperature,
        scale: 5.0 / 9.0,
        offset: 273.15 - 32.0 * 5.0 / 9.0,
    },
    lin(&["B"], Data, 1.0),
    lin(&["kB"], Data, 1e3),
    lin(&["MB"], Data, 1e6),
    lin(&["GB"], Data, 1e9),
    lin(&["KiB"], Data, 1024.0),
    lin(&["MiB"], Data, 1_048_576.0),
    lin(&["GiB"], Data, 1_073_741_824.0),
    lin(&["s", "sec"], Time, 1.0),
    lin(&["min"], Time, 60.0),
    lin(&["h", "hr"], Time, 3600.0),
    lin(&["d", "day", "days"], Time, 86_400.0),
];

/// Conversion errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConvertError {
    /// Input didn't match `<number> <unit> (to|in) <unit>`.
    #[error("expected \"<number> <unit> to <unit>\", e.g. \"10 km to mi\"")]
    Format,
    /// Not a finite number.
    #[error("invalid number {0:?}")]
    Number(String),
    /// Unit not in [`UNITS`].
    #[error("unknown unit {0:?}")]
    UnknownUnit(String),
    /// Units of different dimensions.
    #[error("cannot convert {from:?} to {to:?}: different dimensions ({from_dim:?} vs {to_dim:?})")]
    Incompatible {
        /// Source unit.
        from: String,
        /// Target unit.
        to: String,
        /// Source dimension.
        from_dim: Dimension,
        /// Target dimension.
        to_dim: Dimension,
    },
    /// Below absolute zero.
    #[error("temperature below absolute zero")]
    BelowAbsoluteZero,
}

/// Looks up a unit by name.
#[must_use]
pub fn unit(name: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.names.contains(&name))
}

/// Converts `value` from one unit to another.
///
/// # Errors
/// Unknown units, incompatible dimensions, or a temperature below 0 K.
pub fn convert(value: f64, from: &str, to: &str) -> Result<f64, ConvertError> {
    let f = unit(from).ok_or_else(|| ConvertError::UnknownUnit(from.to_owned()))?;
    let t = unit(to).ok_or_else(|| ConvertError::UnknownUnit(to.to_owned()))?;
    if f.dim != t.dim {
        return Err(ConvertError::Incompatible {
            from: from.to_owned(),
            to: to.to_owned(),
            from_dim: f.dim,
            to_dim: t.dim,
        });
    }
    let base = value * f.scale + f.offset;
    if f.dim == Temperature && base < 0.0 {
        return Err(ConvertError::BelowAbsoluteZero);
    }
    Ok((base - t.offset) / t.scale)
}

/// A conversion result that displays as `10 km = 6.2137 mi`.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion<'a> {
    /// Input value.
    pub input: f64,
    /// Input unit.
    pub from: &'a str,
    /// Output value.
    pub value: f64,
    /// Output unit.
    pub to: &'a str,
}

impl fmt::Display for Conversion<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Round to 6 significant decimals for display; `value` keeps full precision.
        let shown = format!("{:.6}", self.value);
        let shown = shown.trim_end_matches('0').trim_end_matches('.');
        write!(f, "{} {} = {} {}", self.input, self.from, shown, self.to)
    }
}

/// Parses and converts `"<number> <unit> (to|in) <unit>"`. Borrows unit names from `input`.
///
/// # Errors
/// [`ConvertError::Format`], [`ConvertError::Number`] or any [`convert`] error.
pub fn convert_str(input: &str) -> Result<Conversion<'_>, ConvertError> {
    let parts: Vec<&str> = input.split_whitespace().collect();
    let [num, from, kw, to] = parts.as_slice() else {
        return Err(ConvertError::Format);
    };
    if !matches!(*kw, "to" | "in") {
        return Err(ConvertError::Format);
    }
    let input_value: f64 = num
        .parse()
        .map_err(|_| ConvertError::Number((*num).to_owned()))?;
    if !input_value.is_finite() {
        return Err(ConvertError::Number((*num).to_owned()));
    }
    let value = convert(input_value, from, to)?;
    Ok(Conversion {
        input: input_value,
        from,
        value,
        to,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1.0)
    }

    #[test]
    fn known_values() {
        assert!(close(convert(1.0, "mi", "km").unwrap(), 1.609_344));
        assert!(close(convert(1.0, "ft", "in").unwrap(), 12.0));
        assert!(close(convert(1.0, "lb", "oz").unwrap(), 16.0));
        assert!(close(convert(100.0, "C", "F").unwrap(), 212.0));
        assert!(close(convert(-40.0, "F", "C").unwrap(), -40.0));
        assert!(close(convert(0.0, "K", "C").unwrap(), -273.15));
        assert!(close(convert(1.0, "GiB", "MB").unwrap(), 1_073.741_824));
        assert!(close(convert(1.5, "h", "min").unwrap(), 90.0));
    }

    #[test]
    fn round_trips() {
        for u in UNITS {
            for v in UNITS.iter().filter(|v| v.dim == u.dim) {
                let x = 300.0;
                let back = convert(
                    convert(x, u.names[0], v.names[0]).unwrap(),
                    v.names[0],
                    u.names[0],
                )
                .unwrap();
                assert!(
                    close(back, x),
                    "{} -> {} -> back = {back}",
                    u.names[0],
                    v.names[0]
                );
            }
        }
    }

    #[test]
    fn unit_names_are_unique() {
        let mut all: Vec<&str> = UNITS.iter().flat_map(|u| u.names.iter().copied()).collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }

    #[test]
    fn errors() {
        assert!(matches!(
            convert(1.0, "km", "kg"),
            Err(ConvertError::Incompatible { .. })
        ));
        assert_eq!(
            convert(1.0, "parsec", "m"),
            Err(ConvertError::UnknownUnit("parsec".into()))
        );
        assert_eq!(
            convert(-300.0, "C", "K"),
            Err(ConvertError::BelowAbsoluteZero)
        );
        assert_eq!(convert_str("10 km"), Err(ConvertError::Format));
        assert_eq!(
            convert_str("ten km to m"),
            Err(ConvertError::Number("ten".into()))
        );
        assert_eq!(
            convert_str("inf km to m"),
            Err(ConvertError::Number("inf".into()))
        );
    }

    #[test]
    fn display() {
        assert_eq!(
            convert_str("10 km to mi").unwrap().to_string(),
            "10 km = 6.213712 mi"
        );
        assert_eq!(
            convert_str("2 m in cm").unwrap().to_string(),
            "2 m = 200 cm"
        );
    }
}
