//! Runs the `calc` binary.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn argument_mode() {
    let out = Command::new(env!("CARGO_BIN_EXE_calc"))
        .args(["2", "*", "(3", "+", "4)"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "14\n");

    let bad = Command::new(env!("CARGO_BIN_EXE_calc"))
        .arg("1 / 0")
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert_eq!(
        String::from_utf8_lossy(&bad.stderr),
        "error: division by zero\n"
    );
}

#[test]
fn repl_mode_keeps_variables() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_calc"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"x = 4\nx * ans\nsqrt(ans)\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n16\n4\n");
}
