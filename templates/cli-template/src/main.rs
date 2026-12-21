//! Thin binary: parse arguments, call the library, map errors to exit codes.

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = my_cli::Cli::parse();
    let stdout = std::io::stdout();
    match my_cli::run(&cli, &mut stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // `{:#}` prints the whole anyhow context chain on one line.
            eprintln!("error: {e:#}");
            ExitCode::from(my_cli::exit_code(&e))
        }
    }
}
