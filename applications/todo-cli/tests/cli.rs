//! End-to-end tests: run the real binary against a temporary store.

use std::process::{Command, Output};

fn todo(file: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_todo"))
        .arg("--file")
        .arg(file)
        .args(args)
        .env_remove("TODO_FILE")
        .output()
        .expect("binary runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn full_workflow() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("t.json");

    assert_eq!(stdout(&todo(&f, &["add", "buy", "milk"])), "added #1\n");
    assert_eq!(stdout(&todo(&f, &["add", "ship it"])), "added #2\n");
    assert!(stdout(&todo(&f, &["done", "1"])).contains("completed #1: buy milk"));

    let pending = stdout(&todo(&f, &["list", "--pending"]));
    assert!(pending.contains("ship it") && !pending.contains("buy milk"));

    assert!(stdout(&todo(&f, &["clear-done"])).contains("removed 1"));
    assert!(stdout(&todo(&f, &["rm", "2"])).contains("removed #2"));
    assert_eq!(stdout(&todo(&f, &["list"])), "no tasks\n");
}

#[test]
fn errors_use_sysexits_codes() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("t.json");

    let missing = todo(&f, &["done", "42"]);
    assert_eq!(missing.status.code(), Some(66)); // EX_NOINPUT (NotFound)
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no task with id 42"));

    let invalid = todo(&f, &["add", "   "]);
    assert_eq!(invalid.status.code(), Some(65)); // EX_DATAERR (Validation)

    std::fs::write(&f, "garbage").unwrap();
    let corrupt = todo(&f, &["list"]);
    assert_eq!(corrupt.status.code(), Some(65));
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains("corrupted"));
}
