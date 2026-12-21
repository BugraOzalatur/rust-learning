//! Real file-system tests in temporary directories.
use file_organizer::{JOURNAL, apply, plan, scan, undo};
use std::fs;
use std::path::Path;
use std::process::Command;

fn touch(dir: &Path, name: &str, content: &str) {
    fs::write(dir.join(name), content).expect("write test file");
}

#[test]
fn apply_then_undo_restores_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    touch(d, "a.png", "img");
    touch(d, "notes.md", "doc");
    touch(d, ".hidden", "keep");
    fs::create_dir(d.join("subdir")).unwrap();
    fs::create_dir(d.join("Documents")).unwrap();
    touch(&d.join("Documents"), "notes.md", "existing");

    let files = scan(d).unwrap();
    assert_eq!(
        files,
        [Path::new("a.png"), Path::new("notes.md")],
        "hidden files and dirs skipped"
    );
    let moves = plan(&files, |rel| d.join(rel).exists());
    assert_eq!(apply(d, &moves).unwrap(), 2);
    assert_eq!(fs::read_to_string(d.join("Images/a.png")).unwrap(), "img");
    assert_eq!(
        fs::read_to_string(d.join("Documents/notes (1).md")).unwrap(),
        "doc"
    );
    assert_eq!(
        fs::read_to_string(d.join("Documents/notes.md")).unwrap(),
        "existing",
        "never overwritten"
    );
    assert!(d.join(JOURNAL).exists());

    assert_eq!(undo(d).unwrap(), 2);
    assert_eq!(fs::read_to_string(d.join("a.png")).unwrap(), "img");
    assert_eq!(fs::read_to_string(d.join("notes.md")).unwrap(), "doc");
    assert!(!d.join("Images").exists(), "emptied folder removed");
    assert!(
        d.join("Documents/notes.md").exists(),
        "folder with user files kept"
    );
    assert!(!d.join(JOURNAL).exists());
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_moved() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    touch(d, "real.txt", "x");
    std::os::unix::fs::symlink(d.join("real.txt"), d.join("link.txt")).unwrap();
    assert_eq!(scan(d).unwrap(), [Path::new("real.txt")]);
}

#[test]
fn cli_dry_run_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    touch(tmp.path(), "song.mp3", "");
    let out = Command::new(env!("CARGO_BIN_EXE_organize"))
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(
        s.contains("song.mp3 -> Audio/song.mp3") && s.contains("dry run"),
        "{s}"
    );
    assert!(tmp.path().join("song.mp3").exists());

    let applied = Command::new(env!("CARGO_BIN_EXE_organize"))
        .arg(tmp.path())
        .arg("--apply")
        .output()
        .unwrap();
    assert!(applied.status.success());
    assert!(tmp.path().join("Audio/song.mp3").exists());
}
