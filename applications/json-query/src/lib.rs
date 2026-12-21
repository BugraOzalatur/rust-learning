//! A tiny jq-like path language over [`serde_json::Value`].
//!
//! ```text
//! .                 the whole document
//! .users            object field
//! ."odd key"        quoted field name
//! .users[0]         array index (negative counts from the end: [-1] is the last)
//! .users[]          every element (or every value of an object)
//! .users[].name     paths continue after []
//! ```
//!
//! Results are `&Value` borrowed from the input: querying never clones JSON data.
//!
//! ```
//! let doc = serde_json::json!({"users": [{"name": "ada"}, {"name": "linus"}]});
//! let q = json_query::Query::parse(".users[].name").unwrap();
//! assert_eq!(q.run(&doc).unwrap(), [&serde_json::json!("ada"), &serde_json::json!("linus")]);
//! ```

use serde_json::Value;
use thiserror::Error;

/// One step of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// `.name`
    Field(String),
    /// `[i]`
    Index(i64),
    /// `[]`
    Each,
}

/// Query errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QueryError {
    /// Malformed path.
    #[error("invalid query at byte {pos}: {msg}")]
    Parse {
        /// Byte offset.
        pos: usize,
        /// Explanation.
        msg: &'static str,
    },
    /// A step was applied to the wrong JSON type.
    #[error("cannot apply {segment} to {found}")]
    Type {
        /// The step, as written.
        segment: String,
        /// JSON type found.
        found: &'static str,
    },
}

/// A parsed query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    segments: Vec<Segment>,
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

impl Query {
    /// Parses a path such as `.items[0].name`.
    ///
    /// # Errors
    /// [`QueryError::Parse`] with the byte position.
    pub fn parse(src: &str) -> Result<Self, QueryError> {
        let b = src.as_bytes();
        let err = |pos, msg| QueryError::Parse { pos, msg };
        if b.first() != Some(&b'.') {
            return Err(err(0, "a query starts with '.'"));
        }
        let mut segments = Vec::new();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'.' => {
                    i += 1;
                    if b.get(i) == Some(&b'"') {
                        let start = i + 1;
                        let len = src[start..]
                            .find('"')
                            .ok_or(err(i, "unterminated quoted field"))?;
                        segments.push(Segment::Field(src[start..start + len].to_owned()));
                        i = start + len + 1;
                    } else {
                        let start = i;
                        while i < b.len()
                            && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80)
                        {
                            i += 1;
                        }
                        if i > start {
                            segments.push(Segment::Field(src[start..i].to_owned()));
                        } else if i < b.len() && b[i] != b'[' {
                            return Err(err(i, "expected a field name, '\"' or '['"));
                        }
                    }
                }
                b'[' => {
                    let close = src[i..].find(']').ok_or(err(i, "missing ']'"))? + i;
                    let inner = src[i + 1..close].trim();
                    if inner.is_empty() {
                        segments.push(Segment::Each);
                    } else {
                        let n = inner
                            .parse()
                            .map_err(|_| err(i + 1, "index must be an integer"))?;
                        segments.push(Segment::Index(n));
                    }
                    i = close + 1;
                }
                _ => return Err(err(i, "expected '.' or '['")),
            }
        }
        Ok(Self { segments })
    }

    /// The parsed segments.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Runs the query. A missing field or out-of-range index yields `null` (as jq does);
    /// applying a step to the wrong type is an error.
    ///
    /// # Errors
    /// [`QueryError::Type`].
    pub fn run<'v>(&self, doc: &'v Value) -> Result<Vec<&'v Value>, QueryError> {
        static NULL: Value = Value::Null;
        let mut current = vec![doc];
        for seg in &self.segments {
            let mut next = Vec::with_capacity(current.len());
            for v in current {
                match (seg, v) {
                    (Segment::Field(k), Value::Object(m)) => next.push(m.get(k).unwrap_or(&NULL)),
                    (Segment::Field(_) | Segment::Index(_), Value::Null) => next.push(&NULL),
                    (Segment::Index(i), Value::Array(a)) => {
                        let idx = if *i < 0 {
                            a.len().checked_sub(i.unsigned_abs() as usize)
                        } else {
                            usize::try_from(*i).ok()
                        };
                        next.push(idx.and_then(|j| a.get(j)).unwrap_or(&NULL));
                    }
                    (Segment::Each, Value::Array(a)) => next.extend(a.iter()),
                    (Segment::Each, Value::Object(m)) => next.extend(m.values()),
                    (seg, v) => {
                        return Err(QueryError::Type {
                            segment: seg.to_string(),
                            found: type_name(v),
                        });
                    }
                }
            }
            current = next;
        }
        Ok(current)
    }
}

impl std::fmt::Display for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Field(k) => write!(f, ".{k}"),
            Self::Index(i) => write!(f, "[{i}]"),
            Self::Each => f.write_str("[]"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn q(s: &str, doc: &Value) -> Result<Vec<Value>, QueryError> {
        Ok(Query::parse(s)?.run(doc)?.into_iter().cloned().collect())
    }

    #[test]
    fn paths() {
        let doc = json!({"a": {"b": [10, 20, 30]}, "odd key": true, "ünï": 1});
        assert_eq!(q(".", &doc).unwrap(), std::slice::from_ref(&doc));
        assert_eq!(q(".a.b[1]", &doc).unwrap(), [json!(20)]);
        assert_eq!(q(".a.b[-1]", &doc).unwrap(), [json!(30)]);
        assert_eq!(
            q(".a.b[]", &doc).unwrap(),
            [json!(10), json!(20), json!(30)]
        );
        assert_eq!(q(".\"odd key\"", &doc).unwrap(), [json!(true)]);
        assert_eq!(q(".ünï", &doc).unwrap(), [json!(1)]);
        assert_eq!(q(".missing.deeper", &doc).unwrap(), [Value::Null]);
        assert_eq!(q(".a.b[99]", &doc).unwrap(), [Value::Null]);
        assert_eq!(q(".a.b[-99]", &doc).unwrap(), [Value::Null]);
    }

    #[test]
    fn each_then_field() {
        let doc = json!({"users": [{"name": "ada", "age": 36}, {"name": "alan"}]});
        assert_eq!(q(".users[].age", &doc).unwrap(), [json!(36), Value::Null]);
        assert_eq!(
            q(".users[0][]", &doc).unwrap().len(),
            2,
            "[] over an object yields its values"
        );
    }

    #[test]
    fn errors() {
        assert_eq!(
            Query::parse("users"),
            Err(QueryError::Parse {
                pos: 0,
                msg: "a query starts with '.'"
            })
        );
        assert!(matches!(
            Query::parse(".a[1"),
            Err(QueryError::Parse {
                msg: "missing ']'",
                ..
            })
        ));
        assert!(matches!(
            Query::parse(".a[x]"),
            Err(QueryError::Parse { pos: 3, .. })
        ));
        assert!(matches!(
            Query::parse(".\"open"),
            Err(QueryError::Parse { .. })
        ));
        assert!(matches!(
            Query::parse(".a..b"),
            Err(QueryError::Parse { pos: 3, .. })
        ));
        let doc = json!({"n": 5});
        assert_eq!(
            q(".n.x", &doc),
            Err(QueryError::Type {
                segment: ".x".into(),
                found: "number"
            })
        );
        assert_eq!(
            q(".n[]", &doc),
            Err(QueryError::Type {
                segment: "[]".into(),
                found: "number"
            })
        );
    }
}
