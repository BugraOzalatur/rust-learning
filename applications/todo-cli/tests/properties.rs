//! Property-based tests: invariants that must hold for *any* sequence of operations.

use proptest::prelude::*;
use todo_cli::model::TodoList;

#[derive(Debug, Clone)]
enum Op {
    Add(String),
    Complete(u32),
    Remove(u32),
    ClearDone,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        "[a-z ]{0,20}".prop_map(Op::Add),
        (0u32..20).prop_map(Op::Complete),
        (0u32..20).prop_map(Op::Remove),
        Just(Op::ClearDone),
    ]
}

proptest! {
    #[test]
    fn ids_unique_increasing_and_titles_valid(ops in prop::collection::vec(op(), 0..60)) {
        let mut list = TodoList::default();
        let mut last_id = 0;
        for op in ops {
            match op {
                Op::Add(t) => {
                    if let Ok(id) = list.add(&t) {
                        prop_assert!(id > last_id, "ids strictly increase");
                        last_id = id;
                    } else {
                        prop_assert!(t.trim().is_empty(), "only blank titles are rejected here");
                    }
                }
                Op::Complete(id) => { let _ = list.complete(id); }
                Op::Remove(id) => { let _ = list.remove(id); }
                Op::ClearDone => { list.clear_done(); }
            }
            let ids: Vec<u32> = list.iter(false).map(|t| t.id).collect();
            prop_assert!(ids.windows(2).all(|w| w[0] < w[1]), "insertion order kept, no duplicates");
            prop_assert!(list.iter(false).all(|t| !t.title.is_empty() && t.title == t.title.trim()));
        }
    }

    #[test]
    fn serde_round_trip(titles in prop::collection::vec("\\PC{1,30}", 0..20)) {
        let mut list = TodoList::default();
        for t in &titles { let _ = list.add(t); }
        let json = serde_json::to_string(&list).unwrap();
        let back: TodoList = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(back, list);
    }
}
