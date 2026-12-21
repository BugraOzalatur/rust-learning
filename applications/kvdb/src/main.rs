//! `kvdb [--db FILE] [--sync] get|put|del|keys|stats|compact|bench`

use anyhow::Context;
use clap::{Parser, Subcommand};
use kvdb::{Db, Sync};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(version, about = "Log-structured key-value store")]
struct Cli {
    /// Data file.
    #[arg(long, default_value = "data.kv")]
    db: PathBuf,
    /// fsync after every write.
    #[arg(long)]
    sync: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Print a value (raw bytes to stdout).
    Get {
        /// Key.
        key: String,
    },
    /// Store a value.
    Put {
        /// Key.
        key: String,
        /// Value.
        value: String,
    },
    /// Delete a key.
    Del {
        /// Key.
        key: String,
    },
    /// List keys.
    Keys,
    /// Show size statistics.
    Stats,
    /// Reclaim space from overwritten and deleted records.
    Compact,
    /// Measure put/get throughput on a temporary file next to --db.
    Bench {
        /// Number of keys.
        #[arg(default_value_t = 100_000)]
        n: u32,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let sync = if cli.sync { Sync::Always } else { Sync::Never };
    if let Cmd::Bench { n } = cli.cmd {
        return bench(&cli.db.with_extension("bench"), n, sync);
    }
    let (mut db, rec) =
        Db::open(&cli.db, sync).with_context(|| format!("cannot open {}", cli.db.display()))?;
    if rec.truncated_bytes > 0 {
        eprintln!(
            "recovered: dropped {} trailing bytes of an incomplete write",
            rec.truncated_bytes
        );
    }
    match cli.cmd {
        Cmd::Get { key } => match db.get(key.as_bytes())? {
            Some(v) => std::io::stdout()
                .write_all(&v)
                .and_then(|()| writeln!(std::io::stdout()))?,
            None => anyhow::bail!("not found: {key}"),
        },
        Cmd::Put { key, value } => db.put(key.as_bytes(), value.as_bytes())?,
        Cmd::Del { key } => anyhow::ensure!(db.delete(key.as_bytes())?, "not found: {key}"),
        Cmd::Keys => {
            let mut keys: Vec<_> = db
                .keys()
                .map(|k| String::from_utf8_lossy(k).into_owned())
                .collect();
            keys.sort();
            keys.iter().for_each(|k| println!("{k}"));
        }
        Cmd::Stats => {
            let s = db.stats();
            println!(
                "keys {}  file {} bytes  reclaimable {} bytes",
                s.keys, s.file_bytes, s.dead_bytes
            );
        }
        Cmd::Compact => {
            let before = db.stats().file_bytes;
            db.compact()?;
            println!("compacted {before} -> {} bytes", db.stats().file_bytes);
        }
        Cmd::Bench { .. } => unreachable!("handled above"),
    }
    db.flush()?;
    Ok(())
}

fn bench(path: &std::path::Path, n: u32, sync: Sync) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(path); // start fresh; absence is fine
    let (mut db, _) = Db::open(path, sync)?;
    let value = [0x5Au8; 100];
    let t = Instant::now();
    for i in 0..n {
        db.put(format!("key-{i:08}").as_bytes(), &value)?;
    }
    db.flush()?;
    let put = t.elapsed();
    let t = Instant::now();
    for i in 0..n {
        db.get(format!("key-{i:08}").as_bytes())?
            .context("missing key")?;
    }
    let get = t.elapsed();
    let t = Instant::now();
    drop(db);
    let (_db, rec) = Db::open(path, sync)?;
    let reopen = t.elapsed();
    let per = |d: std::time::Duration| f64::from(n) / d.as_secs_f64();
    println!("{n} keys, 100-byte values, sync={sync:?}");
    println!("put    {:>10.0} ops/s ({put:?})", per(put));
    println!("get    {:>10.0} ops/s ({get:?})", per(get));
    println!("reopen {reopen:?} (scanned {} records)", rec.records);
    std::fs::remove_file(path)?;
    Ok(())
}
