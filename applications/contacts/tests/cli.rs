//! End-to-end and property tests.
use proptest::prelude::*;
use std::path::Path;
use std::process::{Command, Output};

fn run(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_contacts"))
        .arg("--file")
        .arg(file)
        .args(args)
        .env_remove("CONTACTS_FILE")
        .output()
        .expect("binary runs")
}

#[test]
fn workflow() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("c.csv");
    assert!(
        run(
            &f,
            &[
                "add",
                "Grace Hopper",
                "grace@navy.mil",
                "--phone",
                "+1 555 010 0000"
            ]
        )
        .status
        .success()
    );
    assert!(
        run(&f, &["add", "Alan Turing", "alan@bletchley.uk"])
            .status
            .success()
    );
    let dup = run(&f, &["add", "Dup", "GRACE@navy.mil"]);
    assert!(dup.status.success(), "local part differs in case: allowed");
    let list = String::from_utf8_lossy(&run(&f, &["list"]).stdout).into_owned();
    assert!(
        list.starts_with("Alan Turing <alan@bletchley.uk>\n"),
        "{list}"
    );
    let found = String::from_utf8_lossy(&run(&f, &["find", "hop"]).stdout).into_owned();
    assert_eq!(found, "Grace Hopper <grace@navy.mil> +1 555 010 0000\n");

    let bad = dir.path().join("bad.csv");
    std::fs::write(&bad, "name,email,phone\nX,x@y.zz,\nY,broken,\n").unwrap();
    let imp = run(&f, &["import", bad.to_str().unwrap()]);
    assert!(!imp.status.success());
    assert!(String::from_utf8_lossy(&imp.stderr).contains("row 2"));
    assert!(
        !String::from_utf8_lossy(&run(&f, &["list"]).stdout).contains("x@y.zz"),
        "all-or-nothing import"
    );
    assert!(!run(&f, &["rm", "nobody@x.io"]).status.success());
}

fn field() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zA-Z0-9 ,\"\n\r=]{0,12}").expect("valid regex")
}

proptest! {
    #[test]
    fn csv_write_parse_round_trip(rows in proptest::collection::vec(proptest::collection::vec(field(), 1..4), 1..5)) {
        let text: String = rows.iter().map(|r| contacts::csv::write_record(r)).collect();
        let parsed = contacts::csv::parse(&text).unwrap();
        // Records consisting of a single empty field are written as blank lines and skipped.
        let expected: Vec<_> = rows.into_iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).collect();
        prop_assert_eq!(parsed, expected);
    }
}
