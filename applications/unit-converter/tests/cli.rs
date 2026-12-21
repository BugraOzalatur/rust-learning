//! Runs the `convert` binary.
use std::process::Command;

#[test]
fn converts_and_reports_errors() {
    let ok = Command::new(env!("CARGO_BIN_EXE_convert"))
        .args(["100", "C", "to", "F"])
        .output()
        .unwrap();
    assert!(ok.status.success());
    assert_eq!(String::from_utf8_lossy(&ok.stdout), "100 C = 212 F\n");

    let bad = Command::new(env!("CARGO_BIN_EXE_convert"))
        .args(["1", "km", "to", "kg"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("different dimensions"));
}
