//! `search index DIR [--out FILE]` · `search query "terms" [--index FILE] [-k N]`

use anyhow::Context;
use clap::{Parser, Subcommand};
use search_engine::{Index, Query};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(version, about = "Full-text search (BM25)")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Index every .md and .txt file under DIR (symlinks not followed).
    Index {
        /// Directory.
        dir: PathBuf,
        /// Output index file.
        #[arg(long, default_value = "search-index.json")]
        out: PathBuf,
    },
    /// Search an index.
    Query {
        /// Query, e.g. `rust "borrow checker" -unsafe`.
        query: String,
        /// Index file.
        #[arg(long, default_value = "search-index.json")]
        index: PathBuf,
        /// Results.
        #[arg(short, default_value_t = 10)]
        k: usize,
    },
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) -> std::io::Result<()> {
    if depth > 32 {
        return Ok(()); // guard against pathological nesting
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let ft = e.file_type()?; // does not follow symlinks
        let p = e.path();
        if ft.is_dir() {
            walk(&p, out, depth + 1)?;
        } else if ft.is_file() && p.extension().is_some_and(|x| x == "md" || x == "txt") {
            out.push(p);
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Index { dir, out } => {
            let t = Instant::now();
            let mut files = Vec::new();
            walk(&dir, &mut files, 0).with_context(|| format!("cannot read {}", dir.display()))?;
            files.sort();
            let mut idx = Index::default();
            let mut bytes = 0;
            for f in &files {
                // Skip unreadable or non-UTF-8 files instead of aborting the whole run.
                match std::fs::read_to_string(f) {
                    Ok(text) => {
                        bytes += text.len();
                        idx.add(&f.display().to_string(), &text);
                    }
                    Err(e) => eprintln!("skipping {}: {e}", f.display()),
                }
            }
            let built = t.elapsed();
            let json = idx.to_json()?;
            std::fs::write(&out, &json)
                .with_context(|| format!("cannot write {}", out.display()))?;
            println!(
                "indexed {} files ({bytes} bytes, {} terms) in {built:?}; index file {} bytes",
                idx.len(),
                idx.terms(),
                json.len()
            );
        }
        Cmd::Query { query, index, k } => {
            let t = Instant::now();
            let bytes = std::fs::read(&index).with_context(|| {
                format!("cannot read {} (run `search index` first)", index.display())
            })?;
            let idx = Index::from_json(&bytes).context("corrupt index file")?;
            let loaded = t.elapsed();
            let q = Query::parse(&query)?;
            let t = Instant::now();
            let hits = idx.search(&q, k);
            let took = t.elapsed();
            for h in &hits {
                let d = idx.doc(h.doc).map_or("?", |d| d.name.as_str());
                println!("{:>7.3}  {d}", h.score);
            }
            eprintln!(
                "{} hit(s); query {took:?}, index load {loaded:?}",
                hits.len()
            );
        }
    }
    Ok(())
}
