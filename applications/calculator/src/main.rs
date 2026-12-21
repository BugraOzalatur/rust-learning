//! `calc`: evaluate expressions given as arguments, or run a REPL on stdin.
//!
//! ```text
//! calc "2 * (3 + 4)"     # prints 14
//! calc                   # REPL: one expression or `name = expr` per line; empty line or EOF quits
//! ```

use calculator::Env;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut env = Env::default();
    if !args.is_empty() {
        return match env.eval_line(&args.join(" ")) {
            Ok(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut failed = false;
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            eprintln!("error: input is not valid UTF-8");
            return ExitCode::FAILURE;
        };
        if line.trim().is_empty() {
            break;
        }
        match env.eval_line(&line) {
            Ok(v) => println!("{v}"),
            Err(e) => {
                failed = true;
                eprintln!("error: {e}");
            }
        }
        // Flush so interactive users see results immediately; ignore a closed pipe.
        let _ = stdout.flush();
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
