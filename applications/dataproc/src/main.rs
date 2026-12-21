//! `dproc run | check | gen`

use anyhow::Context as _;
use clap::{Parser, Subcommand, ValueEnum};
use dataproc::{engine, plan::Plan, spec::Spec};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Streaming, parallel CSV/NDJSON processing")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum GenFormat {
    Csv,
    Ndjson,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Run a pipeline spec. Prints statistics (JSON) to stderr.
    Run {
        /// Spec file (JSON).
        spec: PathBuf,
        /// Override `execution.workers`.
        #[arg(long)]
        workers: Option<usize>,
        /// Also write the statistics to this file.
        #[arg(long)]
        stats: Option<PathBuf>,
    },
    /// Validate a spec without running it.
    Check {
        /// Spec file (JSON).
        spec: PathBuf,
    },
    /// Generate synthetic sales data.
    Gen {
        /// Rows.
        #[arg(long)]
        rows: u64,
        /// Format.
        #[arg(long, value_enum, default_value = "csv")]
        format: GenFormat,
        /// Output file.
        #[arg(long)]
        out: PathBuf,
        /// Make every N-th row malformed (0 = none).
        #[arg(long, default_value_t = 0)]
        bad_every: u64,
        /// Random seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
}

fn load(path: &PathBuf) -> anyhow::Result<Plan> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let spec: Spec =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(Plan::compile(&spec)?)
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Check { spec } => {
            let plan = load(&spec)?;
            println!(
                "ok: {} input columns, {} derived, {} filters, {} output columns, {} workers",
                plan.schema.len(),
                plan.derives.len(),
                plan.filters.len(),
                plan.output_names.len(),
                plan.execution.workers
            );
            Ok(())
        }
        Cmd::Run {
            spec,
            workers,
            stats,
        } => {
            let mut plan = load(&spec)?;
            if let Some(w) = workers {
                plan.execution.workers = w.max(1);
            }
            let s = engine::run(&plan)?;
            let json = serde_json::to_string_pretty(&s)?;
            eprintln!("{json}");
            if let Some(p) = stats {
                std::fs::write(&p, json).with_context(|| format!("writing {}", p.display()))?;
            }
            Ok(())
        }
        Cmd::Gen {
            rows,
            format,
            out,
            bad_every,
            seed,
        } => {
            let file = std::fs::File::create(&out)
                .with_context(|| format!("creating {}", out.display()))?;
            let mut w = BufWriter::with_capacity(1 << 20, file);
            let bad = dataproc::synth::write_sales(
                &mut w,
                rows,
                matches!(format, GenFormat::Ndjson),
                bad_every,
                seed,
            )?;
            w.flush()?;
            eprintln!("wrote {rows} rows ({bad} malformed) to {}", out.display());
            Ok(())
        }
    }
}
