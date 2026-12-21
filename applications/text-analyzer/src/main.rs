//! `textstat [FILE] [--top N] [--json]`: statistics for a file or stdin.

use anyhow::Context;
use clap::Parser;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::PathBuf;
use text_analyzer::Analyzer;

#[derive(Debug, Parser)]
#[command(version, about = "Text statistics and word frequencies")]
struct Cli {
    /// Input file (reads stdin when omitted or `-`).
    file: Option<PathBuf>,
    /// Number of most frequent words to show.
    #[arg(long, default_value_t = 10)]
    top: usize,
    /// Print JSON instead of a table.
    #[arg(long)]
    json: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut a = Analyzer::default();
    match cli.file.as_deref() {
        Some(p) if p.as_os_str() != "-" => {
            let f = File::open(p).with_context(|| format!("cannot open {}", p.display()))?;
            a.read(BufReader::new(f))
                .with_context(|| format!("cannot read {}", p.display()))?;
        }
        _ => a.read(io::stdin().lock()).context("cannot read stdin")?,
    }
    let r = a.report(cli.top);
    if cli.json {
        println!("{}", serde_json::to_string_pretty(&r)?);
        return Ok(());
    }
    println!("lines       {}", r.lines);
    println!("words       {} ({} unique)", r.words, r.unique_words);
    println!("characters  {} ({} bytes)", r.chars, r.bytes);
    println!("sentences   {}", r.sentences);
    println!("avg word    {:.2} chars", r.avg_word_len);
    println!("longest     {}", r.longest_word);
    println!("reading     ~{} min", r.reading_minutes);
    if !r.top.is_empty() {
        println!("\ntop words:");
        let width = r
            .top
            .iter()
            .map(|(w, _)| w.chars().count())
            .max()
            .unwrap_or(0);
        for (w, c) in &r.top {
            println!("  {w:<width$}  {c}");
        }
    }
    Ok(())
}
