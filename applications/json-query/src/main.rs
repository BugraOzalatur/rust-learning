//! `jql QUERY [FILE] [--compact] [--raw]`: query JSON from a file or stdin.
//!
//! Exit codes: 0 success, 1 runtime error (I/O, invalid JSON, type error), 2 usage error.

use anyhow::Context;
use clap::Parser;
use json_query::Query;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Query JSON with paths like .users[0].name")]
struct Cli {
    /// The path query, e.g. `.items[].id`.
    query: String,
    /// Input file (stdin when omitted).
    file: Option<PathBuf>,
    /// One result per line, no indentation.
    #[arg(long, short)]
    compact: bool,
    /// Print strings without quotes.
    #[arg(long, short)]
    raw: bool,
}

/// Upper bound on input size: serde_json builds the whole tree in memory.
const MAX_INPUT: u64 = 256 * 1024 * 1024;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let query = Query::parse(&cli.query)?;
    let mut text = String::new();
    match &cli.file {
        Some(p) => {
            let f =
                std::fs::File::open(p).with_context(|| format!("cannot open {}", p.display()))?;
            BufReader::new(f).take(MAX_INPUT).read_to_string(&mut text)
        }
        None => io::stdin().lock().take(MAX_INPUT).read_to_string(&mut text),
    }
    .context("cannot read input")?;
    // serde_json errors include line and column.
    let doc: serde_json::Value = serde_json::from_str(&text).context("invalid JSON")?;
    let mut out = io::stdout().lock();
    for v in query.run(&doc)? {
        match v {
            serde_json::Value::String(s) if cli.raw => writeln!(out, "{s}")?,
            v if cli.compact => writeln!(out, "{v}")?,
            v => writeln!(out, "{}", serde_json::to_string_pretty(v)?)?,
        }
    }
    Ok(())
}
