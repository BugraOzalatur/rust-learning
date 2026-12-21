//! `fetch URL... [-o DIR] [-j N] [--max-mb M]`: downloads in parallel; exit 1 if any failed.

use clap::Parser;
use downloader::{Options, download_all};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(version, about = "Concurrent downloader with resume and retries")]
struct Cli {
    /// URLs (http/https).
    #[arg(required = true)]
    urls: Vec<String>,
    /// Output directory.
    #[arg(short, long, default_value = ".")]
    out: PathBuf,
    /// Parallel downloads.
    #[arg(short = 'j', long, default_value_t = 4)]
    jobs: usize,
    /// Size limit per file, in MiB.
    #[arg(long, default_value_t = 1024)]
    max_mb: u64,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let opts = Options {
        concurrency: cli.jobs,
        max_bytes: cli.max_mb.saturating_mul(1 << 20),
        ..Options::default()
    };
    let progress = Arc::new(AtomicU64::new(0));
    let p = Arc::clone(&progress);
    let ticker = tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(1));
        loop {
            iv.tick().await;
            eprint!("\r{:>10} KiB received", p.load(Ordering::Relaxed) / 1024);
        }
    });
    let outcomes = match download_all(&cli.urls, &cli.out, opts, progress).await {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    ticker.abort();
    eprintln!();
    let mut failed = 0;
    for o in outcomes {
        match o.result {
            Ok((path, bytes)) => println!("ok    {} ({bytes} bytes) <- {}", path.display(), o.url),
            Err(e) => {
                failed += 1;
                println!("FAIL  {}: {e}", o.url);
            }
        }
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
