//! `bm [--db FILE] add|list|search|tag|rm|tags`

use anyhow::Context;
use bookmarks::{Bookmark, Store};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(version, about = "Bookmarks in SQLite with full-text search")]
struct Cli {
    /// Database file.
    #[arg(long, env = "BOOKMARKS_DB", default_value = "bookmarks.db")]
    db: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Add a bookmark.
    Add {
        /// URL (http or https).
        url: String,
        /// Title.
        #[arg(long, default_value = "")]
        title: String,
        /// Tag (repeatable).
        #[arg(long = "tag", short)]
        tags: Vec<String>,
    },
    /// List bookmarks.
    List {
        /// Only bookmarks with this tag.
        #[arg(long)]
        tag: Option<String>,
    },
    /// Full-text search titles and URLs.
    Search {
        /// Words to search for.
        words: Vec<String>,
    },
    /// Add tags to a bookmark.
    Tag {
        /// Bookmark id.
        id: i64,
        /// Tags.
        #[arg(required = true)]
        tags: Vec<String>,
    },
    /// Delete a bookmark.
    Rm {
        /// Bookmark id.
        id: i64,
    },
    /// List tags with counts.
    Tags,
}

fn print(b: &Bookmark) {
    let tags = if b.tags.is_empty() {
        String::new()
    } else {
        format!(" [{}]", b.tags.join(", "))
    };
    let title = if b.title.is_empty() {
        "(untitled)"
    } else {
        &b.title
    };
    println!("#{:<4} {title}{tags}\n      {}", b.id, b.url);
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut store =
        Store::open(&cli.db).with_context(|| format!("cannot open {}", cli.db.display()))?;
    match cli.cmd {
        Cmd::Add { url, title, tags } => println!("added #{}", store.add(&url, &title, &tags)?),
        Cmd::List { tag } => store.list(tag.as_deref())?.iter().for_each(print),
        Cmd::Search { words } => store.search(&words.join(" "))?.iter().for_each(print),
        Cmd::Tag { id, tags } => store.tag(id, &tags)?,
        Cmd::Rm { id } => store.remove(id)?,
        Cmd::Tags => store
            .tags()?
            .iter()
            .for_each(|(t, n)| println!("{t} ({n})")),
    }
    Ok(())
}
