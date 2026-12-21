//! `expenses [--file F] add|list|report|rm`

use anyhow::Context;
use clap::{Parser, Subcommand};
use expenses::{Date, Ledger, Money};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Track expenses; amounts are exact (integer cents)")]
struct Cli {
    /// Ledger file.
    #[arg(long, short, env = "EXPENSES_FILE", default_value = "expenses.json")]
    file: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Record an expense.
    Add {
        /// Amount, e.g. 12.50.
        amount: Money,
        /// Category, e.g. food.
        category: String,
        /// Date (YYYY-MM-DD); defaults to today (UTC).
        #[arg(long)]
        date: Option<Date>,
        /// Note.
        #[arg(long, default_value = "")]
        note: String,
    },
    /// List expenses.
    List {
        /// Filter: YYYY or YYYY-MM.
        #[arg(long)]
        month: Option<String>,
    },
    /// Totals by category and month.
    Report {
        /// Filter: YYYY or YYYY-MM.
        #[arg(long)]
        month: Option<String>,
    },
    /// Delete an expense.
    Rm {
        /// Id.
        id: u32,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut ledger =
        Ledger::load(&cli.file).with_context(|| format!("cannot load {}", cli.file.display()))?;
    match cli.cmd {
        Cmd::Add {
            amount,
            category,
            date,
            note,
        } => {
            let date = match date {
                Some(d) => d,
                None => Date::today_utc().context("system clock is before 1970")?,
            };
            let id = ledger.add(date, amount, &category, &note)?;
            ledger.save(&cli.file)?;
            println!("added #{id}: {date} {amount} {category}");
        }
        Cmd::List { month } => {
            for e in ledger.filter(month.as_deref()) {
                println!(
                    "#{:<4} {} {:>10}  {:<12} {}",
                    e.id, e.date, e.amount, e.category, e.note
                );
            }
        }
        Cmd::Report { month } => {
            let r = ledger.report(month.as_deref())?;
            println!("{} expense(s), total {}", r.count, r.total);
            println!("\nby category:");
            for (c, m) in &r.by_category {
                println!("  {c:<12} {m:>10}");
            }
            println!("\nby month:");
            for (k, m) in &r.by_month {
                println!("  {k:<12} {m:>10}");
            }
        }
        Cmd::Rm { id } => {
            let e = ledger.remove(id)?;
            ledger.save(&cli.file)?;
            println!("removed #{}: {} {}", e.id, e.date, e.amount);
        }
    }
    Ok(())
}
