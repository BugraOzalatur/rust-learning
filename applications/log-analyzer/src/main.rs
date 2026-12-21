//! `logan [FILES...] [--top N] [--json]`: analyse access logs (stdin when no files).
//! Multiple files are processed in parallel and merged.

use anyhow::Context;
use clap::Parser;
use log_analyzer::Stats;
use rayon::prelude::*;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Access log analysis (Combined Log Format)")]
struct Cli {
    /// Log files; reads stdin if none.
    files: Vec<PathBuf>,
    /// Entries per ranking.
    #[arg(long, default_value_t = 5)]
    top: usize,
    /// JSON output.
    #[arg(long)]
    json: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let stats = if cli.files.is_empty() {
        Stats::read(io::stdin().lock()).context("reading stdin")?
    } else {
        cli.files
            .par_iter()
            .map(|p| {
                let f = File::open(p).with_context(|| format!("cannot open {}", p.display()))?;
                Stats::read(BufReader::with_capacity(256 * 1024, f))
                    .with_context(|| format!("cannot read {}", p.display()))
            })
            .try_reduce(Stats::default, |a, b| Ok(a.merge(&b)))?
    };
    let s = stats.summary(cli.top);
    if cli.json {
        println!("{}", serde_json::to_string_pretty(&s)?);
        return Ok(());
    }
    println!(
        "requests {}  malformed {}  bytes {}",
        s.requests, s.malformed, s.bytes
    );
    if !s.first_malformed_lines.is_empty() {
        println!("first malformed lines: {:?}", s.first_malformed_lines);
    }
    let classes: Vec<String> = s
        .status_classes
        .iter()
        .map(|(c, n)| format!("{c}={n}"))
        .collect();
    println!(
        "status   {}  (5xx rate {:.2}%)",
        classes.join(" "),
        s.server_error_rate * 100.0
    );
    if let Some([p50, p95, p99]) = s.latency_p50_p95_p99_us {
        println!(
            "latency  p50≤{:.1}ms p95≤{:.1}ms p99≤{:.1}ms (approx.)",
            ms(p50),
            ms(p95),
            ms(p99)
        );
    }
    for (title, list) in [
        ("top paths", &s.top_paths),
        ("top error paths", &s.top_error_paths),
        ("top clients", &s.top_ips),
        ("busiest hours", &s.busiest_hours),
    ] {
        if !list.is_empty() {
            println!("\n{title}:");
            list.iter().for_each(|(k, n)| println!("  {n:>8}  {k}"));
        }
    }
    Ok(())
}

#[expect(clippy::cast_precision_loss, reason = "display only")]
fn ms(us: u64) -> f64 {
    us as f64 / 1000.0
}
