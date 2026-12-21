//! `notes-client [--base-url URL] list | get ID | create TITLE [BODY] | delete ID`
//!
//! Start the server with `cd templates/api-template && cargo run`.

use anyhow::Context;
use clap::{Parser, Subcommand};
use notes_client::{Client, NewNote, Retry};
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(version, about = "Client for the api-template notes service")]
struct Cli {
    /// Service base URL.
    #[arg(long, env = "NOTES_URL", default_value = "http://127.0.0.1:3000")]
    base_url: String,
    /// Per-request timeout in seconds.
    #[arg(long, default_value_t = 10)]
    timeout: u64,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// List notes.
    List,
    /// Show one note.
    Get {
        /// Id.
        id: u64,
    },
    /// Create a note.
    Create {
        /// Title.
        title: String,
        /// Body.
        #[arg(default_value = "")]
        body: String,
    },
    /// Delete a note.
    Delete {
        /// Id.
        id: u64,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let c = Client::new(
        &cli.base_url,
        Duration::from_secs(cli.timeout),
        Retry::default(),
    )?;
    match cli.cmd {
        Cmd::List => {
            for n in c.list().await.context("list failed")? {
                println!("#{} {}", n.id, n.title);
            }
        }
        Cmd::Get { id } => {
            let n = c
                .get(id)
                .await
                .with_context(|| format!("get #{id} failed"))?;
            println!("#{} {}\n\n{}", n.id, n.title, n.body);
        }
        Cmd::Create { title, body } => {
            let n = c
                .create(&NewNote {
                    title: &title,
                    body: &body,
                })
                .await
                .context("create failed")?;
            println!("created #{}", n.id);
        }
        Cmd::Delete { id } => {
            c.delete(id)
                .await
                .with_context(|| format!("delete #{id} failed"))?;
            println!("deleted #{id}");
        }
    }
    Ok(())
}
