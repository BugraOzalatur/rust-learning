//! Runs the binary end to end.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(input: &str) -> (Option<i32>, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_my-app"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn summarizes_valid_input() {
    let (code, out, _) = run("21.5\n19.0\n\n");
    assert_eq!(code, Some(0));
    assert_eq!(out.trim(), "n=2 min=190 max=215 mean=202");
}

#[test]
fn reports_bad_lines_with_line_numbers() {
    let (code, _, err) = run("1.0\nabc\n");
    assert_eq!(code, Some(65));
    assert_eq!(err.trim(), "error: line 2: invalid reading \"abc\"");
}
