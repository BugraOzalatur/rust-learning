//! End-to-end tests: run the real binary as a user would.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_my-cli"))
}

#[test]
fn counts_files_in_text_and_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    let f = dir.path().join("in.txt");
    std::fs::write(&f, "a b\nc\n").expect("write");

    let out = bin().arg(&f).output().expect("run");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert!(
        text.trim_start().starts_with("2        3        6"),
        "{text}"
    );

    let out = bin()
        .arg("--format")
        .arg("json")
        .arg(&f)
        .output()
        .expect("run");
    let json = String::from_utf8(out.stdout).expect("utf-8");
    assert!(json.contains(r#""lines":2,"words":3,"bytes":6"#), "{json}");
}

#[test]
fn missing_file_gives_exit_66_and_a_clear_message() {
    let out = bin().arg("does-not-exist.txt").output().expect("run");
    assert_eq!(out.status.code(), Some(66));
    let err = String::from_utf8(out.stderr).expect("utf-8");
    assert!(
        err.starts_with("error: opening does-not-exist.txt:"),
        "{err}"
    );
}

#[test]
fn reads_stdin_and_honours_env_var() {
    use std::io::Write;
    let mut child = bin()
        .env("MY_CLI_FORMAT", "json")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"x y z\n")
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    assert_eq!(
        String::from_utf8(out.stdout).expect("utf-8").trim(),
        r#"{"name":"-","lines":1,"words":3,"bytes":6}"#
    );
}
