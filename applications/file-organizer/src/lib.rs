//! Sorts the files of one directory into sub-folders by type.
//!
//! The work is split into a pure **plan** ([`plan`]) and a side-effecting **apply** ([`apply`]),
//! so the plan can be shown (dry run), tested without touching the disk, and reversed
//! ([`undo`]) from the journal that [`apply`] writes.
//!
//! Safety rules: only regular files directly inside the directory are moved; hidden files,
//! sub-directories and symlinks are left alone; an existing file is never overwritten
//! (name collisions get ` (1)`, ` (2)`, ... suffixes).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Name of the journal written into the organized directory.
pub const JOURNAL: &str = ".organize-journal.json";

/// Destination folder for a file extension (case-insensitive).
#[must_use]
pub fn category(ext: Option<&str>) -> &'static str {
    let ext = ext.map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "heic") => "Images",
        Some("pdf" | "doc" | "docx" | "txt" | "md" | "odt" | "rtf" | "xlsx" | "csv" | "pptx") => {
            "Documents"
        }
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a") => "Audio",
        Some("mp4" | "mkv" | "mov" | "avi" | "webm") => "Video",
        Some("zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "xz") => "Archives",
        Some(
            "rs" | "py" | "js" | "ts" | "go" | "c" | "h" | "cpp" | "java" | "sh" | "toml" | "json"
            | "yaml" | "yml",
        ) => "Code",
        _ => "Other",
    }
}

/// One planned move, with paths relative to the organized directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    /// Current file name.
    pub from: PathBuf,
    /// Destination, `Category/name`.
    pub to: PathBuf,
}

/// Lists the regular, non-hidden files directly inside `dir`, sorted by name.
///
/// # Errors
/// I/O errors reading the directory.
pub fn scan(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        // `DirEntry::file_type` does not follow symlinks: a symlink is neither file nor dir here.
        if entry.file_type()?.is_file() {
            files.push(PathBuf::from(name));
        }
    }
    files.sort();
    Ok(files)
}

/// Computes the moves for `files`. `exists` reports whether a relative destination is taken;
/// it is a parameter so the planner is pure and testable without a file system.
pub fn plan(files: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Vec<Move> {
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let mut moves = Vec::new();
    for from in files {
        let folder = category(from.extension().and_then(OsStr::to_str));
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        let ext = from
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let mut to = Path::new(folder).join(from);
        let mut n = 1;
        while exists(&to) || taken.contains(&to) {
            to = Path::new(folder).join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        taken.insert(to.clone());
        moves.push(Move {
            from: from.clone(),
            to,
        });
    }
    moves
}

/// Executes `moves` inside `dir` and writes the journal. Stops at the first error; moves
/// already done are recorded in the journal so they can be undone.
///
/// Not atomic against concurrent changes: a file created at the destination between the
/// existence check and `rename` would be replaced (std has no portable no-replace rename).
///
/// # Errors
/// I/O errors; [`io::ErrorKind::AlreadyExists`] if a destination appeared since planning.
pub fn apply(dir: &Path, moves: &[Move]) -> io::Result<usize> {
    let mut done: Vec<Move> = Vec::with_capacity(moves.len());
    let result = moves.iter().try_for_each(|m| {
        let to = dir.join(&m.to);
        if to.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", m.to.display()),
            ));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(dir.join(&m.from), &to)?;
        done.push(m.clone());
        Ok(())
    });
    if !done.is_empty() {
        let json = serde_json::to_vec_pretty(&done).map_err(io::Error::other)?;
        fs::write(dir.join(JOURNAL), json)?;
    }
    result.map(|()| done.len())
}

/// Reverses the moves recorded in the journal (newest first), removes emptied category
/// folders, and deletes the journal.
///
/// # Errors
/// I/O errors, a missing/invalid journal, or an original name that is taken again.
pub fn undo(dir: &Path) -> io::Result<usize> {
    let journal = dir.join(JOURNAL);
    let moves: Vec<Move> =
        serde_json::from_slice(&fs::read(&journal)?).map_err(io::Error::other)?;
    for m in moves.iter().rev() {
        let original = dir.join(&m.from);
        if original.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already exists", m.from.display()),
            ));
        }
        fs::rename(dir.join(&m.to), original)?;
        if let Some(parent) = m.to.parent() {
            // Only succeeds if empty; a non-empty folder (user files) is kept on purpose.
            let _ = fs::remove_dir(dir.join(parent));
        }
    }
    fs::remove_file(journal)?;
    Ok(moves.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn categories_ignore_case() {
        assert_eq!(category(Some("JPG")), "Images");
        assert_eq!(category(Some("rs")), "Code");
        assert_eq!(category(None), "Other");
        assert_eq!(category(Some("weird")), "Other");
    }

    #[test]
    fn plan_resolves_collisions_with_disk_and_within_plan() {
        let files = [p("a.txt"), p("A.TXT"), p("photo.png"), p("README")];
        // Pretend Documents/a.txt and Documents/a (1).txt already exist on disk.
        let on_disk = [p("Documents/a.txt"), p("Documents/a (1).txt")];
        let moves = plan(&files, |path| on_disk.iter().any(|d| d == path));
        let targets: Vec<_> = moves.iter().map(|m| m.to.clone()).collect();
        assert_eq!(
            targets,
            [
                p("Documents/a (2).txt"),
                p("Documents/A.TXT"),
                p("Images/photo.png"),
                p("Other/README")
            ]
        );
        let dup = plan(&[p("x.txt"), p("x.txt")], |_| false);
        assert_eq!(dup[1].to, p("Documents/x (1).txt"));
    }
}
