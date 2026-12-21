//! File-backed database: migrations on reopen, schema-version guard, CLI.
use bookmarks::{BookmarkError, Store};
use std::process::Command;

#[test]
fn reopen_keeps_data_and_does_not_rerun_migrations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.db");
    {
        let mut s = Store::open(&path).unwrap();
        s.add("https://example.com", "Example", &["x".into()])
            .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), 2);
    assert_eq!(s.search("example").unwrap().len(), 1, "FTS index persisted");
}

#[test]
fn refuses_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    assert!(matches!(
        Store::open(&path),
        Err(BookmarkError::SchemaTooNew {
            found: 99,
            supported: 2
        })
    ));
}

#[test]
fn cli_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("cli.db");
    let bm = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_bookmarks"))
            .arg("--db")
            .arg(&db)
            .args(args)
            .env_remove("BOOKMARKS_DB")
            .output()
            .expect("runs")
    };
    assert!(
        bm(&[
            "add",
            "https://www.rust-lang.org",
            "--title",
            "Rust",
            "-t",
            "lang"
        ])
        .status
        .success()
    );
    let found = String::from_utf8_lossy(&bm(&["search", "rust"]).stdout).into_owned();
    assert!(
        found.contains("Rust [lang]") && found.contains("https://www.rust-lang.org"),
        "{found}"
    );
    let dup = bm(&["add", "https://www.rust-lang.org"]);
    assert!(!dup.status.success());
    assert!(String::from_utf8_lossy(&dup.stderr).contains("already bookmarked"));
}
