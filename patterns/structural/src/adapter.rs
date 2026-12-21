//! # Adapter
//!
//! **Problem.** Code expects interface A; you have a type with interface B
//! (often from another crate).
//!
//! **Rust idiom.** Implement your trait directly for the foreign type (allowed
//! by the orphan rule, because the *trait* is local). If both trait and type
//! are foreign, wrap the type in a local newtype.
//!
//! **Drawback.** Each adapter is code to maintain. If the trait has just one
//! implementation, you may not need the trait at all.

/// What our code needs: a sink for log lines.
pub trait LineSink {
    /// Writes one line (without a trailing newline).
    fn write_line(&mut self, line: &str);
}

/// Adapter 1: the trait is local, so it can be implemented for `Vec<String>` directly.
impl LineSink for Vec<String> {
    fn write_line(&mut self, line: &str) {
        self.push(line.to_owned());
    }
}

/// Adapter 2: any `std::io::Write` (a foreign trait) wrapped in a local newtype.
#[derive(Debug)]
pub struct IoSink<W: std::io::Write> {
    inner: W,
    /// The first I/O error, kept rather than ignored (`write_line` can't return it).
    pub error: Option<std::io::Error>,
}

impl<W: std::io::Write> IoSink<W> {
    /// Wraps a writer.
    pub fn new(inner: W) -> Self {
        Self { inner, error: None }
    }

    /// Returns the writer.
    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: std::io::Write> LineSink for IoSink<W> {
    fn write_line(&mut self, line: &str) {
        if self.error.is_none()
            && let Err(e) = writeln!(self.inner, "{line}")
        {
            self.error = Some(e);
        }
    }
}

/// Code written against the target interface only.
pub fn emit_report(sink: &mut dyn LineSink, items: &[(&str, u32)]) {
    for (name, n) in items {
        sink.write_line(&format!("{name}: {n}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_code_two_adapted_sinks() {
        let items = [("a", 1), ("b", 2)];
        let mut v: Vec<String> = Vec::new();
        emit_report(&mut v, &items);
        assert_eq!(v, ["a: 1", "b: 2"]);

        let mut io = IoSink::new(Vec::<u8>::new());
        emit_report(&mut io, &items);
        assert!(io.error.is_none());
        assert_eq!(io.into_inner(), b"a: 1\nb: 2\n");
    }
}
