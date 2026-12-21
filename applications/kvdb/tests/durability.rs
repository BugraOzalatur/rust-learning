//! Crash recovery, corruption handling, compaction, and a model-based property test.
use kvdb::{Db, DbError, Sync};
use proptest::prelude::*;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};

fn open(p: &std::path::Path) -> Db {
    Db::open(p, Sync::Never).expect("open").0
}

#[test]
fn survives_truncation_at_every_byte_of_the_last_record() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("db");
    {
        let mut db = open(&p);
        db.put(b"a", b"first").unwrap();
        db.put(b"b", b"second").unwrap();
        db.flush().unwrap();
    }
    let full = std::fs::read(&p).unwrap();
    let last_record_start = 12 + 1 + 5; // header + "a" + "first"
    for cut in last_record_start..full.len() {
        std::fs::write(&p, &full[..cut]).unwrap();
        let (mut db, rec) = Db::open(&p, Sync::Never).unwrap();
        assert_eq!(
            rec.truncated_bytes,
            (cut - last_record_start) as u64,
            "cut at {cut}"
        );
        assert_eq!(db.get(b"a").unwrap().as_deref(), Some(&b"first"[..]));
        assert_eq!(
            db.get(b"b").unwrap(),
            None,
            "torn record discarded (cut at {cut})"
        );
        db.put(b"c", b"after").unwrap(); // appends follow the valid prefix
        drop(db);
        assert_eq!(open(&p).get(b"c").unwrap().as_deref(), Some(&b"after"[..]));
    }
}

#[test]
fn bit_flip_and_absurd_lengths_stop_recovery_safely() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("db");
    {
        let mut db = open(&p);
        db.put(b"k1", b"v1").unwrap();
        db.put(b"k2", b"v2").unwrap();
    }
    let mut bytes = std::fs::read(&p).unwrap();
    let second = 12 + 2 + 2;
    bytes[second + 12 + 1] ^= 0x01; // flip a bit in the second key
    std::fs::write(&p, &bytes).unwrap();
    let (mut db, rec) = Db::open(&p, Sync::Never).unwrap();
    assert_eq!((rec.records, rec.truncated_bytes), (1, 16));
    assert!(db.get(b"k1").unwrap().is_some());
    drop(db);

    // A header claiming a 4 GiB value must not allocate 4 GiB.
    let mut f = OpenOptions::new().append(true).open(&p).unwrap();
    f.write_all(&[0, 0, 0, 0, 1, 0, 0, 0, 0xFE, 0xFF, 0xFF, 0xFF, b'x'])
        .unwrap();
    drop(f);
    let (_, rec) = Db::open(&p, Sync::Never).unwrap();
    assert_eq!(rec.truncated_bytes, 13);
}

#[test]
fn corruption_after_open_is_reported_on_read() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("db");
    let mut db = open(&p);
    db.put(b"key", b"value").unwrap();
    db.flush().unwrap();
    let mut f = OpenOptions::new().write(true).open(&p).unwrap();
    f.seek(SeekFrom::Start(12 + 3)).unwrap();
    f.write_all(b"V").unwrap(); // flip the value behind the store's back
    drop(f);
    assert!(matches!(db.get(b"key"), Err(DbError::Corrupt(0))));
}

#[test]
fn compaction_reclaims_space_and_preserves_data() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("db");
    let mut db = open(&p);
    for i in 0..100u32 {
        db.put(b"hot", &i.to_le_bytes()).unwrap();
        db.put(format!("k{i}").as_bytes(), b"v").unwrap();
    }
    for i in 0..50u32 {
        db.delete(format!("k{i}").as_bytes()).unwrap();
    }
    let before = db.stats();
    assert_eq!(before.keys, 51);
    assert!(before.dead_bytes > before.file_bytes / 2);
    db.compact().unwrap();
    let after = db.stats();
    assert_eq!((after.keys, after.dead_bytes), (51, 0));
    assert_eq!(
        after.file_bytes,
        before.file_bytes - before.dead_bytes,
        "exactly the dead bytes reclaimed"
    );
    assert_eq!(db.get(b"hot").unwrap().unwrap(), 99u32.to_le_bytes());
    db.put(b"new", b"x").unwrap();
    drop(db);
    let mut db = open(&p);
    assert_eq!(db.get(b"new").unwrap().as_deref(), Some(&b"x"[..]));
    assert_eq!(db.get(b"k10").unwrap(), None);
    assert_eq!(db.stats().dead_bytes, 0);

    // A stale compaction file from a crash is discarded on open.
    std::fs::write(p.with_extension("compact"), b"garbage").unwrap();
    drop(db);
    let _ = open(&p);
    assert!(!p.with_extension("compact").exists());
}

#[test]
fn limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = open(&dir.path().join("db"));
    assert!(matches!(db.put(b"", b"v"), Err(DbError::KeySize)));
    assert!(matches!(
        db.put(&vec![b'k'; kvdb::MAX_KEY + 1], b"v"),
        Err(DbError::KeySize)
    ));
    assert!(matches!(
        db.put(b"k", &vec![0; kvdb::MAX_VALUE + 1]),
        Err(DbError::ValueSize)
    ));
    assert!(!db.delete(b"missing").unwrap());
}

#[derive(Debug, Clone)]
enum Op {
    Put(u8, Vec<u8>),
    Del(u8),
    Reopen,
    Compact,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        5 => (0u8..16, proptest::collection::vec(any::<u8>(), 0..64)).prop_map(|(k, v)| Op::Put(k, v)),
        2 => (0u8..16).prop_map(Op::Del),
        1 => Just(Op::Reopen),
        1 => Just(Op::Compact),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn behaves_like_a_hashmap(ops in proptest::collection::vec(op(), 1..60)) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("db");
        let mut db = open(&p);
        let mut model: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
        for op in ops {
            match op {
                Op::Put(k, v) => { db.put(&[k], &v).unwrap(); model.insert(vec![k], v); }
                Op::Del(k) => { prop_assert_eq!(db.delete(&[k]).unwrap(), model.remove(&vec![k]).is_some()); }
                Op::Reopen => { drop(db); db = open(&p); }
                Op::Compact => db.compact().unwrap(),
            }
            prop_assert_eq!(db.stats().keys, model.len());
        }
        for k in 0u8..16 {
            prop_assert_eq!(db.get(&[k]).unwrap(), model.get(&vec![k]).cloned());
        }
        let s = db.stats();
        drop(db);
        let reopened = open(&p).stats();
        prop_assert_eq!(reopened.dead_bytes, s.dead_bytes, "dead-byte accounting matches a fresh scan");
    }
}
