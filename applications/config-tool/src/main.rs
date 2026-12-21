//! `cfg [--config FILE] [--set k=v]... show | check | get KEY`
//!
//! Exit codes: 0 OK, 78 invalid configuration (`EX_CONFIG`), 1 other errors.

use anyhow::Context;
use clap::{Parser, Subcommand};
use config_tool::{Loader, SECRET_KEYS};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Layered configuration: defaults < file < APP_* env < --set"
)]
struct Cli {
    /// TOML file (optional).
    #[arg(long, short)]
    config: Option<PathBuf>,
    /// Override, e.g. `server.port=9000` (repeatable).
    #[arg(long = "set", short)]
    sets: Vec<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Print the effective configuration with the source of each value.
    Show,
    /// Validate only.
    Check,
    /// Print one value (refuses secrets unless --reveal).
    Get {
        /// Dotted key, e.g. server.port.
        key: String,
        /// Allow printing a secret.
        #[arg(long)]
        reveal: bool,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let mut loader = Loader::new();
    if let Some(path) = &cli.config {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        loader = loader.file(&path.display().to_string(), &text);
    }
    let loaded = match loader.env(std::env::vars()).overrides(&cli.sets).load() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(78));
        }
    };
    match cli.cmd {
        Cmd::Show => print!("{}", loaded.render()),
        Cmd::Check => println!("configuration OK"),
        Cmd::Get { key, reveal } => {
            anyhow::ensure!(
                reveal || !SECRET_KEYS.contains(&key.as_str()),
                "`{key}` is secret; pass --reveal to print it"
            );
            let v = loaded
                .get(&key)
                .with_context(|| format!("unknown key `{key}`"))?;
            match v {
                toml::Value::String(s) => println!("{s}"),
                other => println!("{other}"),
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
