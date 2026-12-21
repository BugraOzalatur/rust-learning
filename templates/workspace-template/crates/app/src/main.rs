//! `printf "21.5\n19.0\n" | cargo run -p my-app`

use std::io::BufRead;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut readings = Vec::new();
    for (i, line) in std::io::stdin().lock().lines().enumerate() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("error: reading stdin: {e}");
                return ExitCode::from(74);
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        match my_core::Reading::parse(&line) {
            Ok(r) => readings.push(r),
            Err(e) => {
                eprintln!("error: line {}: {e}", i + 1);
                return ExitCode::from(65);
            }
        }
    }
    match my_core::summarize(&readings) {
        Some(s) => {
            println!(
                "n={} min={} max={} mean={}",
                readings.len(),
                s.min.tenths(),
                s.max.tenths(),
                s.mean_tenths
            );
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("error: no readings");
            ExitCode::from(65)
        }
    }
}
