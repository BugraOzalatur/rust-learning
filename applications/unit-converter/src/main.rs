//! `convert 10 km to mi` · `convert --list`

use std::process::ExitCode;
use unit_converter::{UNITS, convert_str};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--list") {
        for u in UNITS {
            println!("{:?}: {}", u.dim, u.names.join(", "));
        }
        return ExitCode::SUCCESS;
    }
    match convert_str(&args.join(" ")) {
        Ok(c) => {
            println!("{c}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
