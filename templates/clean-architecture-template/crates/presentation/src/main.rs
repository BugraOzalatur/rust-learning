//! `library <store-file> add <isbn> <title> | lend <isbn> <member> | return <isbn>`
//!
//! Presentation: parse input, call a use case, render the result or map the error to an
//! exit code (2 = rule/input error, 1 = infrastructure).

use application::UseCaseError;
use infrastructure::FileBooks;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = || {
        eprintln!(
            "usage: library <store> add <isbn> <title> | lend <isbn> <member> | return <isbn>"
        );
        ExitCode::from(2)
    };
    let [store, cmd, rest @ ..] = args.as_slice() else {
        return usage();
    };
    let mut repo = match FileBooks::open(store) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let result = match (cmd.as_str(), rest) {
        ("add", [isbn, title @ ..]) if !title.is_empty() => {
            application::add_book(&mut repo, isbn, &title.join(" "))
                .map(|i| format!("added {}", i.as_str()))
        }
        ("lend", [isbn, member]) => {
            application::lend_book(&mut repo, isbn, member).map(|()| format!("lent to {member}"))
        }
        ("return", [isbn]) => {
            application::return_book(&mut repo, isbn).map(|who| format!("returned by {who}"))
        }
        _ => return usage(),
    };
    match result {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e @ UseCaseError::Repo(_)) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
