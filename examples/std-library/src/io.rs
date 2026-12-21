//! `std::io`, `std::fs` and `std::path`: streaming, buffering, errors and atomic writes.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;

// ANCHOR: generic_io
/// Counts lines and the longest line from any reader: a file, a socket, stdin, or a byte
/// slice in tests. Streams with constant memory; `read_line` reuses one buffer.
///
/// # Errors
/// Propagates I/O errors (including invalid UTF-8, reported as `InvalidData`).
pub fn line_stats(input: impl Read) -> io::Result<(usize, usize)> {
    let mut reader = BufReader::new(input);
    let mut line = String::new();
    let (mut lines, mut longest) = (0, 0);
    while reader.read_line(&mut line)? != 0 {
        lines += 1;
        longest = longest.max(line.trim_end_matches(['\n', '\r']).chars().count());
        line.clear();
    }
    Ok((lines, longest))
}
// ANCHOR_END: generic_io

// ANCHOR: bufwriter
/// Writes `n` numbered lines. Without `BufWriter` every `writeln!` is a system call.
/// `flush` (or `into_inner`) reports errors that `drop` would swallow.
///
/// # Errors
/// I/O errors.
pub fn write_numbered(out: impl Write, n: usize) -> io::Result<()> {
    let mut w = BufWriter::new(out);
    for i in 1..=n {
        writeln!(w, "{i}: line")?;
    }
    w.flush()
}
// ANCHOR_END: bufwriter

// ANCHOR: atomic_write
/// Replaces `path` atomically: write a temporary file in the same directory, `sync_all`,
/// then `rename` over the target. Readers see the old or the new contents, never a mix.
/// (Same directory, because `rename` is only atomic within one filesystem.)
///
/// # Errors
/// I/O errors; the target is unchanged if any step fails.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let tmp = dir.join(format!(".{}.tmp", name.to_string_lossy()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        // Best effort: the temporary file may not exist; the original error matters more.
        let _ = fs::remove_file(&tmp);
    }
    result
}
// ANCHOR_END: atomic_write

// ANCHOR: error_kind
/// Reads a config file, treating "not found" as "use defaults" and every other error as fatal.
///
/// # Errors
/// Any I/O error except `NotFound`.
pub fn read_optional(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
// ANCHOR_END: error_kind

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_and_buffering() {
        assert_eq!(
            line_stats("ab\r\nçöü\n\nlast".as_bytes()).expect("read"),
            (4, 4)
        );
        let bad: &[u8] = &[b'a', 0xff, b'\n'];
        assert_eq!(
            line_stats(bad).expect_err("invalid utf-8").kind(),
            io::ErrorKind::InvalidData
        );
        let mut out = Vec::new();
        write_numbered(&mut out, 3).expect("write");
        assert_eq!(out, b"1: line\n2: line\n3: line\n");
    }

    #[test]
    fn files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let p = dir.path().join("config.toml");
        assert_eq!(read_optional(&p).expect("missing is fine"), None);
        write_atomic(&p, b"v = 1").expect("write");
        write_atomic(&p, b"v = 2").expect("overwrite");
        assert_eq!(read_optional(&p).expect("read").as_deref(), Some("v = 2"));
        let names: Vec<_> = fs::read_dir(dir.path())
            .expect("ls")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["config.toml"], "no temporary file left behind");
        assert!(
            read_optional(dir.path()).is_err(),
            "a directory is a real error, not 'missing'"
        );
    }
}
