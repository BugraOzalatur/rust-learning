//! Typed values and the strict conversions from CSV text and JSON.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Column type declared in the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Type {
    /// 64-bit signed integer.
    Int,
    /// Finite 64-bit float (NaN and infinities are rejected at input).
    Float,
    /// `true`/`false` (CSV also accepts `1`/`0`).
    Bool,
    /// UTF-8 text.
    String,
}

impl Type {
    /// True for `Int` and `Float`.
    #[must_use]
    pub const fn is_numeric(self) -> bool {
        matches!(self, Self::Int | Self::Float)
    }
}

/// One field.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Missing (only in nullable columns).
    Null,
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Finite float.
    Float(f64),
    /// Text.
    Str(String),
}

impl Value {
    /// Numeric view (`Int` widened to `f64`).
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            #[expect(
                clippy::cast_precision_loss,
                reason = "mixed int/float arithmetic is float arithmetic"
            )]
            Self::Int(i) => Some(*i as f64),
            Self::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Total order within comparable kinds: numbers with numbers, text with text, bools with
    /// bools. `None` across kinds or with `Null`.
    #[must_use]
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(b)),
            (Self::Str(a), Self::Str(b)) => Some(a.cmp(b)),
            (Self::Bool(a), Self::Bool(b)) => Some(a.cmp(b)),
            (a, b) => a.as_f64()?.partial_cmp(&b.as_f64()?),
        }
    }

    /// JSON form for NDJSON output.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(b) => (*b).into(),
            Self::Int(i) => (*i).into(),
            Self::Float(f) => serde_json::Number::from_f64(*f)
                .map_or(serde_json::Value::Null, serde_json::Value::Number),
            Self::Str(s) => s.as_str().into(),
        }
    }

    /// Text form for CSV output (`Null` is the empty field). Floats use Rust's shortest
    /// round-trip formatting.
    pub fn write_csv(&self, out: &mut String) {
        use std::fmt::Write as _;
        // Writing into a String cannot fail.
        let _ = match self {
            Self::Null => Ok(()),
            Self::Bool(b) => write!(out, "{b}"),
            Self::Int(i) => write!(out, "{i}"),
            Self::Float(f) => write!(out, "{f}"),
            Self::Str(s) => {
                out.push_str(s);
                Ok(())
            }
        };
    }
}

/// Why a field was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FieldError {
    /// Empty or absent in a non-nullable column.
    #[error("missing value")]
    Missing,
    /// Not valid UTF-8.
    #[error("not valid UTF-8")]
    Utf8,
    /// Could not be read as the column's type.
    #[error("expected {expected:?}, got {got:?}")]
    Type {
        /// Declared type.
        expected: Type,
        /// Offending text (truncated to 40 bytes).
        got: String,
    },
}

fn snippet(s: &str) -> String {
    let mut end = s.len().min(40);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

/// Parses a CSV field. Numbers and booleans are trimmed; text is kept verbatim.
///
/// # Errors
/// [`FieldError`] if the field is missing (non-nullable), not UTF-8 or not of the type.
pub fn from_csv(raw: &[u8], ty: Type, nullable: bool) -> Result<Value, FieldError> {
    let s = std::str::from_utf8(raw).map_err(|_| FieldError::Utf8)?;
    let t = s.trim();
    if t.is_empty() && !(ty == Type::String && !s.is_empty()) {
        return if nullable {
            Ok(Value::Null)
        } else {
            Err(FieldError::Missing)
        };
    }
    let bad = || FieldError::Type {
        expected: ty,
        got: snippet(s),
    };
    match ty {
        Type::Int => t.parse().map(Value::Int).map_err(|_| bad()),
        Type::Float => match t.parse::<f64>() {
            Ok(f) if f.is_finite() => Ok(Value::Float(f)),
            _ => Err(bad()),
        },
        Type::Bool => match t {
            "true" | "1" => Ok(Value::Bool(true)),
            "false" | "0" => Ok(Value::Bool(false)),
            _ => Err(bad()),
        },
        Type::String => Ok(Value::Str(s.to_owned())),
    }
}

/// Converts a JSON field strictly: an `Int` column accepts only integral numbers in `i64` range,
/// a `String` column only strings.
///
/// # Errors
/// [`FieldError`] if missing (non-nullable) or of the wrong JSON type.
pub fn from_json(
    v: Option<&serde_json::Value>,
    ty: Type,
    nullable: bool,
) -> Result<Value, FieldError> {
    let v = match v {
        None | Some(serde_json::Value::Null) => {
            return if nullable {
                Ok(Value::Null)
            } else {
                Err(FieldError::Missing)
            };
        }
        Some(v) => v,
    };
    let converted = match ty {
        Type::Int => v.as_i64().map(Value::Int),
        Type::Float => v.as_f64().filter(|f| f.is_finite()).map(Value::Float),
        Type::Bool => v.as_bool().map(Value::Bool),
        Type::String => v.as_str().map(|s| Value::Str(s.to_owned())),
    };
    converted.ok_or_else(|| FieldError::Type {
        expected: ty,
        got: snippet(&v.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn csv_fields_are_strict() {
        assert_eq!(from_csv(b" 42 ", Type::Int, false), Ok(Value::Int(42)));
        assert_eq!(
            from_csv(b"1e3", Type::Float, false),
            Ok(Value::Float(1000.0))
        );
        assert!(from_csv(b"NaN", Type::Float, false).is_err());
        assert!(from_csv(b"inf", Type::Float, false).is_err());
        assert!(from_csv(b"4.5", Type::Int, false).is_err());
        assert!(
            from_csv(b"9223372036854775808", Type::Int, false).is_err(),
            "i64 overflow"
        );
        assert_eq!(from_csv(b"1", Type::Bool, false), Ok(Value::Bool(true)));
        assert_eq!(from_csv(b"", Type::Int, true), Ok(Value::Null));
        assert_eq!(from_csv(b"", Type::Int, false), Err(FieldError::Missing));
        assert_eq!(
            from_csv(b"  ", Type::String, false),
            Ok(Value::Str("  ".into())),
            "text is verbatim"
        );
        assert_eq!(from_csv(b"", Type::String, true), Ok(Value::Null));
        assert_eq!(
            from_csv(&[0xff], Type::String, false),
            Err(FieldError::Utf8)
        );
    }

    #[test]
    fn json_fields_are_strict() {
        assert_eq!(
            from_json(Some(&json!(7)), Type::Int, false),
            Ok(Value::Int(7))
        );
        assert!(from_json(Some(&json!(7.5)), Type::Int, false).is_err());
        assert!(
            from_json(Some(&json!("7")), Type::Int, false).is_err(),
            "no implicit string→number"
        );
        assert_eq!(
            from_json(Some(&json!(7)), Type::Float, false),
            Ok(Value::Float(7.0))
        );
        assert_eq!(from_json(None, Type::String, true), Ok(Value::Null));
        assert_eq!(
            from_json(Some(&json!(null)), Type::Bool, false),
            Err(FieldError::Missing)
        );
    }

    #[test]
    fn comparison_and_output_forms() {
        assert_eq!(
            Value::Int(2).compare(&Value::Float(2.5)),
            Some(Ordering::Less)
        );
        assert_eq!(Value::Str("a".into()).compare(&Value::Int(1)), None);
        assert_eq!(Value::Null.compare(&Value::Null), None);
        let mut s = String::new();
        Value::Float(0.1).write_csv(&mut s);
        Value::Null.write_csv(&mut s);
        assert_eq!(s, "0.1");
        assert_eq!(Value::Float(2.0).to_json(), json!(2.0));
    }
}
