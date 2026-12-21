//! `contacts [--file F] add|list|find|rm|import|export`

use anyhow::Context;
use clap::{Parser, Subcommand};
use contacts::{Book, Contact};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "A small contact book stored as CSV")]
struct Cli {
    /// Contact store.
    #[arg(long, short, env = "CONTACTS_FILE", default_value = "contacts.csv")]
    file: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Add a contact.
    Add {
        /// Full name.
        name: String,
        /// Email address.
        email: String,
        /// Phone number.
        #[arg(long, default_value = "")]
        phone: String,
    },
    /// List all contacts.
    List,
    /// Search by name, email or phone digits.
    Find {
        /// Query.
        query: String,
    },
    /// Remove by email.
    Rm {
        /// Email address.
        email: String,
    },
    /// Merge contacts from another CSV file (all rows validated first; nothing is added on error).
    Import {
        /// CSV file with a name,email,phone header.
        path: PathBuf,
    },
    /// Print the book as CSV.
    Export {
        /// Prefix cells that a spreadsheet could execute as formulas.
        #[arg(long)]
        spreadsheet_safe: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut book =
        Book::load(&cli.file).with_context(|| format!("cannot load {}", cli.file.display()))?;
    let changed = match cli.cmd {
        Cmd::Add { name, email, phone } => {
            book.add(Contact::new(&name, &email, &phone)?)?;
            true
        }
        Cmd::List => {
            book.all().iter().for_each(|c| println!("{c}"));
            false
        }
        Cmd::Find { query } => {
            book.search(&query).for_each(|c| println!("{c}"));
            false
        }
        Cmd::Rm { email } => {
            anyhow::ensure!(book.remove(&email), "no contact with email {email}");
            true
        }
        Cmd::Import { path } => {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let incoming =
                Book::from_csv(&text).with_context(|| format!("invalid {}", path.display()))?;
            let mut merged = book.clone();
            for c in incoming.all() {
                merged.add(c.clone())?;
            }
            println!("imported {} contact(s)", incoming.all().len());
            book = merged;
            true
        }
        Cmd::Export { spreadsheet_safe } => {
            print!("{}", book.to_csv(spreadsheet_safe));
            false
        }
    };
    if changed {
        book.save(&cli.file)
            .with_context(|| format!("cannot save {}", cli.file.display()))?;
    }
    Ok(())
}
