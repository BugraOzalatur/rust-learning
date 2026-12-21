//! End-to-end through the binary and the file adapter.

use std::process::Command;

fn run(store: &std::path::Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_library"))
        .arg(store)
        .args(args)
        .output()
        .expect("run");
    let text = if out.status.success() {
        out.stdout
    } else {
        out.stderr
    };
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&text).trim().to_owned(),
    )
}

#[test]
fn lending_workflow_persists_across_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("books.tsv");
    let isbns = [
        "9780306406157",
        "9781861972712",
        "9780131103627",
        "9780262033848",
    ];
    for (i, isbn) in isbns.iter().enumerate() {
        assert_eq!(run(&store, &["add", isbn, "Book", &i.to_string()]).0, 0);
    }
    for isbn in &isbns[..3] {
        assert_eq!(
            run(&store, &["lend", isbn, "ada"]),
            (0, "lent to ada".into())
        );
    }
    assert_eq!(
        run(&store, &["lend", isbns[3], "ada"]),
        (2, "error: member already has 3 books".into())
    );
    assert_eq!(
        run(&store, &["lend", isbns[0], "bob"]),
        (2, "error: book is already lent to someone".into())
    );
    assert_eq!(
        run(&store, &["return", isbns[0]]),
        (0, "returned by ada".into())
    );
    assert_eq!(run(&store, &["lend", isbns[3], "ada"]).0, 0);
    assert_eq!(
        run(&store, &["add", "123", "x"]),
        (2, "error: invalid ISBN \"123\"".into())
    );
}
