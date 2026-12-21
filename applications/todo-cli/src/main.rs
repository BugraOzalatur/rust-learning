//! `todo`: a small CLI task manager.
//!
//! ```text
//! todo add "write the handbook"
//! todo list --pending
//! todo done 1
//! todo rm 1
//! todo clear-done
//! ```
//! The store path comes from `--file`, then `$TODO_FILE`, then `./todo.json`.

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use todo_cli::{TodoError, store};

#[derive(Debug, Parser)]
#[command(version, about = "A small CLI task manager")]
struct Cli {
    /// Path to the JSON store.
    #[arg(long, short, env = "TODO_FILE", default_value = "todo.json")]
    file: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Add a task.
    Add {
        /// Task title.
        title: Vec<String>,
    },
    /// List tasks.
    List {
        /// Only show tasks that are not done.
        #[arg(long)]
        pending: bool,
    },
    /// Mark a task as done.
    Done {
        /// Task id.
        id: u32,
    },
    /// Remove a task.
    Rm {
        /// Task id.
        id: u32,
    },
    /// Remove all completed tasks.
    ClearDone,
}

fn run(cli: Cli) -> Result<(), TodoError> {
    let mut list = store::load(&cli.file)?;
    match cli.command {
        Command::Add { title } => {
            let id = list.add(&title.join(" "))?;
            store::save(&cli.file, &list)?;
            println!("added #{id}");
        }
        Command::List { pending } => {
            let mut any = false;
            for t in list.iter(pending) {
                any = true;
                println!(
                    "{:>4} [{}] {}",
                    t.id,
                    if t.done { "x" } else { " " },
                    t.title
                );
            }
            if !any {
                println!("no tasks");
            }
        }
        Command::Done { id } => {
            let title = list.complete(id)?.title.clone();
            store::save(&cli.file, &list)?;
            println!("completed #{id}: {title}");
        }
        Command::Rm { id } => {
            let task = list.remove(id)?;
            store::save(&cli.file, &list)?;
            println!("removed #{}: {}", task.id, task.title);
        }
        Command::ClearDone => {
            let n = list.clear_done();
            store::save(&cli.file, &list)?;
            println!("removed {n} completed task(s)");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // The CLI user is also the operator, so the full chain is appropriate here.
            eprintln!("error: {}", error_handling::display_chain(&e));
            ExitCode::from(e.kind().exit_code())
        }
    }
}
