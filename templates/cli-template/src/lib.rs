//! `my-cli`: counts lines, words and bytes (a tiny `wc`). Replace with your tool.
//!
//! All logic lives here so it can be tested without spawning a process.

use anyhow::Context;
use clap::{Parser, ValueEnum};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;

/// Command-line interface (also documents `--help`).
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// Files to read; reads standard input when none are given.
    pub files: Vec<PathBuf>,
    /// Output format.
    #[arg(long, value_enum, default_value_t = Format::Text, env = "MY_CLI_FORMAT")]
    pub format: Format,
}

/// Output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// Human-readable columns.
    Text,
    /// One JSON object per input.
    Json,
}

/// Counts for one input.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Newline-terminated lines (plus a final unterminated line).
    pub lines: u64,
    /// Whitespace-separated words.
    pub words: u64,
    /// Bytes.
    pub bytes: u64,
}

/// Counts from any reader, streaming line by line, so memory use is
/// independent of input size. Invalid UTF-8 is counted by bytes, not rejected.
///
/// # Errors
/// I/O errors from `input`.
pub fn count(input: impl Read) -> std::io::Result<Counts> {
    let mut reader = BufReader::new(input);
    let mut buf = Vec::new();
    let mut c = Counts::default();
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(c);
        }
        c.bytes += n as u64;
        c.lines += 1;
        c.words += buf
            .split(u8::is_ascii_whitespace)
            .filter(|w| !w.is_empty())
            .count() as u64;
    }
}

/// Exit codes (sysexits-style): 66 = cannot open input, 74 = I/O error, 1 = other.
#[must_use]
pub fn exit_code(e: &anyhow::Error) -> u8 {
    match e
        .root_cause()
        .downcast_ref::<std::io::Error>()
        .map(std::io::Error::kind)
    {
        Some(std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied) => 66,
        Some(_) => 74,
        None => 1,
    }
}

/// Runs the tool, writing results to `out`.
///
/// # Errors
/// Unreadable inputs (with the file name as context) or write failures.
pub fn run(cli: &Cli, out: &mut impl Write) -> anyhow::Result<()> {
    let mut results = Vec::new();
    if cli.files.is_empty() {
        results.push((
            "-".to_owned(),
            count(std::io::stdin().lock()).context("reading stdin")?,
        ));
    }
    for path in &cli.files {
        let file =
            std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        results.push((
            path.display().to_string(),
            count(file).with_context(|| format!("reading {}", path.display()))?,
        ));
    }
    for (name, c) in &results {
        match cli.format {
            Format::Text => writeln!(out, "{:>8} {:>8} {:>8} {name}", c.lines, c.words, c.bytes)?,
            Format::Json => writeln!(
                out,
                r#"{{"name":{},"lines":{},"words":{},"bytes":{}}}"#,
                json_string(name),
                c.lines,
                c.words,
                c.bytes
            )?,
        }
    }
    Ok(())
}

/// Minimal JSON string escaping, enough for file names. (Use serde_json for anything bigger.)
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_wc() {
        assert_eq!(count(&b""[..]).expect("in-memory"), Counts::default());
        assert_eq!(
            count(&b"one two\nthree\n"[..]).expect("in-memory"),
            Counts {
                lines: 2,
                words: 3,
                bytes: 14
            }
        );
        assert_eq!(count(&b"no newline"[..]).expect("in-memory").lines, 1);
        assert_eq!(
            count(&[0xff, b' ', 0xfe][..])
                .expect("invalid UTF-8 is fine")
                .words,
            2
        );
    }

    #[test]
    fn json_escaping() {
        assert_eq!(json_string("a\"b\\c\n"), r#""a\"b\\c\u000a""#);
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
