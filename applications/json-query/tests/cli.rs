//! Runs the `jql` binary.
use std::process::Command;

fn jql(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_jql"))
        .args(args)
        .output()
        .expect("binary runs")
}

#[test]
fn queries_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("d.json");
    std::fs::write(&p, r#"{"items":[{"id":1,"tag":"a"},{"id":2,"tag":"b"}]}"#).unwrap();
    let p = p.to_str().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&jql(&[".items[].id", p, "-c"]).stdout),
        "1\n2\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&jql(&[".items[-1].tag", p, "-r"]).stdout),
        "b\n"
    );
}

#[test]
fn reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("bad.json");
    std::fs::write(&p, "{\n  \"a\": 1,\n}").unwrap();
    let out = jql(&[".a", p.to_str().unwrap()]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("invalid JSON") && err.contains("line 3"),
        "{err}"
    );

    let bad_query = jql(&["a"]);
    assert!(String::from_utf8_lossy(&bad_query.stderr).contains("query starts with '.'"));
}
