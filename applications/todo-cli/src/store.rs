//! JSON persistence with atomic replacement.
//!
//! Writes go to a temporary file in the same directory, which is flushed
//! with `sync_all` and then renamed over the target. On POSIX filesystems
//! `rename` within one directory is atomic, so a crash leaves either the old
//! or the new file and never a half-written one. Full durability would also
//! need an fsync of the parent directory; that is omitted and documented in
//! the README.

use crate::TodoError;
use crate::model::TodoList;
use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Loads the list. A missing file is an empty list, not an error.
///
/// # Errors
/// I/O failures other than "not found", or a corrupt file.
pub fn load(path: &Path) -> Result<TodoList, TodoError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(TodoList::default()),
        Err(source) => {
            return Err(TodoError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    serde_json::from_slice(&bytes).map_err(|source| TodoError::Corrupt {
        path: path.to_owned(),
        source,
    })
}

/// Saves atomically (see module docs).
///
/// # Errors
/// Any I/O failure while writing, syncing or renaming.
pub fn save(path: &Path, list: &TodoList) -> Result<(), TodoError> {
    let io_err = |source| TodoError::Io {
        path: path.to_owned(),
        source,
    };
    let tmp = tmp_path(path);

    let write = || -> std::io::Result<()> {
        let file = File::create(&tmp)?;
        let mut w = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut w, list)?; // serde_json::Error converts into io::Error
        w.write_all(b"\n")?;
        let file = w
            .into_inner()
            .map_err(std::io::IntoInnerError::into_error)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    };

    write().map_err(|e| {
        let _ = fs::remove_file(&tmp); // best effort; the original error matters more
        io_err(e)
    })
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let list = load(&dir.path().join("none.json")).unwrap();
        assert_eq!(list.iter(false).count(), 0);
    }

    #[test]
    fn round_trip_and_no_tmp_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("todo.json");
        let mut list = TodoList::default();
        list.add("write docs").unwrap();
        save(&path, &list).unwrap();
        assert_eq!(load(&path).unwrap(), list);
        assert!(!tmp_path(&path).exists());
    }

    #[test]
    fn corrupt_file_is_reported_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("todo.json");
        fs::write(&path, b"{ not json").unwrap();
        assert!(matches!(load(&path), Err(TodoError::Corrupt { .. })));
        assert_eq!(
            fs::read(&path).unwrap(),
            b"{ not json",
            "user data preserved"
        );
    }
}
