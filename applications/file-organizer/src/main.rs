//! `organize DIR` (dry run) · `organize DIR --apply` · `organize DIR --undo`

use anyhow::{Context, bail};
use clap::Parser;
use file_organizer::{apply, plan, scan, undo};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Sort files into folders by type (dry run unless --apply)"
)]
struct Cli {
    /// Directory to organize.
    dir: PathBuf,
    /// Perform the moves (otherwise only print the plan).
    #[arg(long, conflicts_with = "undo")]
    apply: bool,
    /// Reverse the last --apply using the journal.
    #[arg(long)]
    undo: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if !cli.dir.is_dir() {
        bail!("{} is not a directory", cli.dir.display());
    }
    if cli.undo {
        let n = undo(&cli.dir).context("undo failed")?;
        println!("restored {n} file(s)");
        return Ok(());
    }
    let files = scan(&cli.dir).with_context(|| format!("cannot read {}", cli.dir.display()))?;
    let moves = plan(&files, |rel| cli.dir.join(rel).exists());
    if moves.is_empty() {
        println!("nothing to do");
        return Ok(());
    }
    for m in &moves {
        println!("{} -> {}", m.from.display(), m.to.display());
    }
    if cli.apply {
        let n =
            apply(&cli.dir, &moves).context("apply failed (completed moves are in the journal)")?;
        println!("moved {n} file(s); undo with --undo");
    } else {
        println!("dry run: {} move(s); re-run with --apply", moves.len());
    }
    Ok(())
}
