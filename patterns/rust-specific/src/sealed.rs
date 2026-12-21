//! # Sealed traits
//!
//! **Problem.** You expose a trait so that users can *call* it, for example
//! as a bound in generic functions. You need to add methods later without a
//! breaking change, or you rely on knowing every implementor (exhaustive
//! reasoning, safety invariants).
//!
//! **Solution.** Make a public trait require a supertrait from a private
//! module. Downstream crates can name and use `Format`, but they cannot
//! implement it, because they cannot name `private::Sealed`.
//! (Rust API Guidelines, C-SEALED.)
//!
//! ```compile_fail,E0277
//! use patterns_rust_specific::sealed::Format;
//! struct Yaml;
//! impl Format for Yaml {           // error[E0277]: the trait bound `Yaml: Sealed` is not satisfied
//!     const EXTENSION: &'static str = "yaml";
//!     fn render(fields: &[(&str, &str)]) -> String { String::new() }
//! }
//! ```
//!
//! **When to avoid.** Extensibility is the point of the trait (plugins, user-defined codecs).

mod private {
    pub trait Sealed {}
}

/// An output format. Sealed: only this crate implements it.
pub trait Format: private::Sealed {
    /// File extension.
    const EXTENSION: &'static str;
    /// Renders key/value pairs.
    fn render(fields: &[(&str, &str)]) -> String;
}

/// `key=value` lines.
#[derive(Debug)]
pub enum Env {}
/// CSV with a header row.
#[derive(Debug)]
pub enum Csv {}

impl private::Sealed for Env {}
impl private::Sealed for Csv {}

impl Format for Env {
    const EXTENSION: &'static str = "env";
    fn render(fields: &[(&str, &str)]) -> String {
        fields.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }
}

impl Format for Csv {
    const EXTENSION: &'static str = "csv";
    fn render(fields: &[(&str, &str)]) -> String {
        let header: Vec<&str> = fields.iter().map(|(k, _)| *k).collect();
        let row: Vec<&str> = fields.iter().map(|(_, v)| *v).collect();
        format!("{}\n{}\n", header.join(","), row.join(","))
    }
}

/// Generic code over the sealed set.
#[must_use]
pub fn export<F: Format>(name: &str, fields: &[(&str, &str)]) -> (String, String) {
    (format!("{name}.{}", F::EXTENSION), F::render(fields))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports() {
        let f = [("a", "1"), ("b", "2")];
        assert_eq!(
            export::<Env>("cfg", &f),
            ("cfg.env".into(), "a=1\nb=2\n".into())
        );
        assert_eq!(
            export::<Csv>("cfg", &f),
            ("cfg.csv".into(), "a,b\n1,2\n".into())
        );
    }
}
