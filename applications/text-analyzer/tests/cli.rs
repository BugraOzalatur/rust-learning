//! Runs the `textstat` binary.
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn file_and_json_output() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("in.txt");
    std::fs::write(&p, "one two two\nthree three three.\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_textstat"))
        .arg(&p)
        .args(["--top", "1", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["words"], 6);
    assert_eq!(v["top"][0][0], "three");
    assert_eq!(v["top"][0][1], 3);
}

#[test]
fn stdin_and_missing_file() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_textstat"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"hello hello world")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("words       3 (2 unique)"), "{s}");

    let bad = Command::new(env!("CARGO_BIN_EXE_textstat"))
        .arg("/definitely/missing.txt")
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("cannot open /definitely/missing.txt"));
}
