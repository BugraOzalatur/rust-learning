//! Properties: heap top-k equals a full sort; persistence round-trips; CLI end to end.
use proptest::prelude::*;
use search_engine::{Index, Query};
use std::process::Command;

proptest! {
    #[test]
    fn top_k_matches_full_sort(docs in proptest::collection::vec("[abc ]{0,30}", 1..40), k in 1usize..10) {
        let mut i = Index::default();
        for (n, d) in docs.iter().enumerate() {
            i.add(&n.to_string(), d);
        }
        let q = Query::parse("a OR b").unwrap();
        let all = i.search(&q, usize::MAX);
        let top = i.search(&q, k);
        prop_assert_eq!(&top[..], &all[..k.min(all.len())]);
        let back = Index::from_json(&i.to_json().unwrap()).unwrap();
        prop_assert_eq!(back.search(&q, k), top);
    }
}

#[test]
fn cli_indexes_and_queries() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("docs");
    std::fs::create_dir_all(docs.join("sub")).unwrap();
    std::fs::write(
        docs.join("a.md"),
        "The borrow checker enforces ownership rules.",
    )
    .unwrap();
    std::fs::write(
        docs.join("sub/b.txt"),
        "Ownership in Rust: moves and borrows.",
    )
    .unwrap();
    std::fs::write(docs.join("ignored.rs"), "borrow checker").unwrap();
    let idx = dir.path().join("i.json");
    let bin = env!("CARGO_BIN_EXE_search");
    let out = Command::new(bin)
        .arg("index")
        .arg(&docs)
        .arg("--out")
        .arg(&idx)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with("indexed 2 files"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let q = Command::new(bin)
        .args(["query", "\"borrow checker\"", "--index"])
        .arg(&idx)
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&q.stdout);
    assert_eq!(s.lines().count(), 1, "{s}");
    assert!(s.contains("a.md"));
    let bad = Command::new(bin)
        .args(["query", "\"open", "--index"])
        .arg(&idx)
        .output()
        .unwrap();
    assert!(!bad.status.success());
}
