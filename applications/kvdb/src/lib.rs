//! A persistent, log-structured key-value store (the Bitcask design).
//!
//! **Layout.** One append-only file. Each record:
//!
//! ```text
//! crc32 (4) | key_len (4) | val_len (4, u32::MAX = tombstone) | key | value
//! ```
//! The CRC covers everything after itself. All integers are little-endian.
//!
//! **Index.** A `HashMap<key, (offset, val_len)>` in memory: `get` is one hash lookup plus one
//! positioned read; `put` is one append. The index is rebuilt by scanning the log on open.
//!
//! **Recovery.** Scanning stops at the first record that is incomplete or fails its checksum
//! (a torn write from a crash); the file is truncated there. Lengths are validated *before*
//! allocating, so a corrupted length can't trigger a huge allocation.
//!
//! **Compaction.** Overwrites and deletes leave dead records. [`Db::compact`] writes the live
//! records to a new file, `fsync`s it, renames it over the log, and `fsync`s the directory. A
//! crash at any point leaves either the old or the new complete file.
//!
//! **Concurrency.** Single process, single writer (`&mut self`). Not safe for two processes on
//! the same file: no file locking (a production store would take an exclusive `flock`).

pub mod crc32;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Largest key.
pub const MAX_KEY: usize = 1024;
/// Largest value.
pub const MAX_VALUE: usize = 16 << 20;
const HEADER: u64 = 12;
const TOMBSTONE: u32 = u32::MAX;

/// When writes reach stable storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    /// `fsync` after every write: durable on return, slow.
    Always,
    /// Leave it to the OS (and [`Db::flush`]): fast; a crash or power loss can lose recent
    /// writes, but never corrupts older ones (recovery truncates the torn tail).
    Never,
}

/// Errors.
#[derive(Debug, Error)]
pub enum DbError {
    /// Key empty or above [`MAX_KEY`].
    #[error("key must be 1-{MAX_KEY} bytes")]
    KeySize,
    /// Value above [`MAX_VALUE`].
    #[error("value must be at most {MAX_VALUE} bytes")]
    ValueSize,
    /// A record that passed recovery failed its checksum on read (corruption after open).
    #[error("corrupt record at offset {0}")]
    Corrupt(u64),
    /// File system.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What [`Db::open`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Recovery {
    /// Valid records scanned.
    pub records: u64,
    /// Bytes cut off the end (0 after a clean shutdown).
    pub truncated_bytes: u64,
}

/// Index entry.
#[derive(Debug, Clone, Copy)]
struct Loc {
    offset: u64, // of the record header
    val_len: u32,
}

/// The store.
#[derive(Debug)]
pub struct Db {
    path: PathBuf,
    writer: BufWriter<File>,
    reader: File,
    index: HashMap<Vec<u8>, Loc>,
    end: u64,
    dead_bytes: u64,
    sync: Sync,
}

/// Statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// Live keys.
    pub keys: usize,
    /// Log size in bytes.
    pub file_bytes: u64,
    /// Bytes in overwritten/deleted records (reclaimable by compaction).
    pub dead_bytes: u64,
}

fn encode(key: &[u8], value: Option<&[u8]>) -> Vec<u8> {
    let vlen = value.map_or(TOMBSTONE, |v| u32::try_from(v.len()).unwrap_or(TOMBSTONE));
    let klen = u32::try_from(key.len()).unwrap_or(0);
    let mut rec = Vec::with_capacity(HEADER as usize + key.len() + value.map_or(0, <[u8]>::len));
    rec.extend_from_slice(&[0; 4]);
    rec.extend_from_slice(&klen.to_le_bytes());
    rec.extend_from_slice(&vlen.to_le_bytes());
    rec.extend_from_slice(key);
    if let Some(v) = value {
        rec.extend_from_slice(v);
    }
    let crc = crc32::crc32(&rec[4..]);
    rec[..4].copy_from_slice(&crc.to_le_bytes());
    rec
}

fn record_len(klen: u32, vlen: u32) -> u64 {
    HEADER
        + u64::from(klen)
        + if vlen == TOMBSTONE {
            0
        } else {
            u64::from(vlen)
        }
}

/// A decoded record.
struct Record {
    key: Vec<u8>,
    /// `None` for a tombstone.
    value: Option<Vec<u8>>,
    /// Bytes on disk, header included.
    len: u64,
}

/// Reads one record at the reader's position. `Ok(None)` = end of valid data (clean EOF, torn
/// tail, or checksum mismatch).
fn read_record(r: &mut impl Read) -> io::Result<Option<Record>> {
    let mut h = [0u8; HEADER as usize];
    match r.read_exact(&mut h) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let crc = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let klen = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
    let vlen = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
    // Validate before allocating: a corrupted length must not cause a giant allocation.
    if klen == 0 || klen as usize > MAX_KEY || (vlen != TOMBSTONE && vlen as usize > MAX_VALUE) {
        return Ok(None);
    }
    let body_len = record_len(klen, vlen) - HEADER;
    let mut body = vec![0; usize::try_from(body_len).unwrap_or(0)];
    match r.read_exact(&mut body) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let mut c = crc32::Crc32::default();
    c.update(&h[4..]);
    c.update(&body);
    if c.finish() != crc {
        return Ok(None);
    }
    let value = (vlen != TOMBSTONE).then(|| body.split_off(klen as usize));
    body.truncate(klen as usize);
    Ok(Some(Record {
        key: body,
        value,
        len: record_len(klen, vlen),
    }))
}

fn sync_dir(path: &Path) -> io::Result<()> {
    // On Unix, a rename is only durable once the directory entry is synced.
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        })?
        .sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path; // directories can't be opened for syncing on Windows; rename is metadata-journaled
    Ok(())
}

impl Db {
    /// Opens or creates the store at `path`, recovering from a crash if needed.
    ///
    /// # Errors
    /// I/O errors.
    pub fn open(path: &Path, sync: Sync) -> Result<(Self, Recovery), DbError> {
        // A leftover from a crash during compaction: the original log is still intact.
        let tmp = path.with_extension("compact");
        if tmp.exists() {
            std::fs::remove_file(&tmp)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;
        let mut index = HashMap::new();
        let mut offset = 0u64;
        let mut records = 0;
        let mut r = BufReader::new(file.try_clone()?);
        while let Some(Record { key, value, len }) = read_record(&mut r)? {
            records += 1;
            match value {
                Some(v) => {
                    index.insert(
                        key,
                        Loc {
                            offset,
                            val_len: u32::try_from(v.len()).unwrap_or(0),
                        },
                    );
                }
                None => {
                    index.remove(&key);
                }
            }
            offset += len;
        }
        // Dead bytes = everything in the valid prefix not referenced by the index.
        let live: u64 = index
            .iter()
            .map(|(k, l)| record_len(u32::try_from(k.len()).unwrap_or(0), l.val_len))
            .sum();
        let truncated = file.metadata()?.len() - offset;
        if truncated > 0 {
            file.set_len(offset)?; // drop the torn tail so new appends follow valid data
            file.sync_all()?;
        }
        let db = Self {
            path: path.to_owned(),
            reader: file.try_clone()?,
            writer: BufWriter::new(file),
            index,
            end: offset,
            dead_bytes: offset - live,
            sync,
        };
        Ok((
            db,
            Recovery {
                records,
                truncated_bytes: truncated,
            },
        ))
    }

    fn append(&mut self, rec: &[u8]) -> Result<u64, DbError> {
        let at = self.end;
        self.writer.write_all(rec)?;
        if self.sync == Sync::Always {
            self.writer.flush()?;
            self.writer.get_ref().sync_data()?;
        }
        self.end += rec.len() as u64;
        Ok(at)
    }

    /// Stores `value` under `key`.
    ///
    /// # Errors
    /// Size limits or I/O.
    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), DbError> {
        if key.is_empty() || key.len() > MAX_KEY {
            return Err(DbError::KeySize);
        }
        if value.len() > MAX_VALUE {
            return Err(DbError::ValueSize);
        }
        let offset = self.append(&encode(key, Some(value)))?;
        let loc = Loc {
            offset,
            val_len: u32::try_from(value.len()).unwrap_or(0),
        };
        if let Some(old) = self.index.insert(key.to_vec(), loc) {
            self.dead_bytes += record_len(u32::try_from(key.len()).unwrap_or(0), old.val_len);
        }
        Ok(())
    }

    /// Deletes `key`; returns whether it existed.
    ///
    /// # Errors
    /// I/O.
    pub fn delete(&mut self, key: &[u8]) -> Result<bool, DbError> {
        let Some(old) = self.index.remove(key) else {
            return Ok(false);
        };
        let rec = encode(key, None);
        let len = rec.len() as u64;
        self.append(&rec)?;
        self.dead_bytes += record_len(u32::try_from(key.len()).unwrap_or(0), old.val_len) + len;
        Ok(true)
    }

    /// Reads the value of `key`, verifying its checksum.
    ///
    /// # Errors
    /// [`DbError::Corrupt`] if the stored record no longer matches its checksum; I/O.
    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, DbError> {
        let Some(loc) = self.index.get(key).copied() else {
            return Ok(None);
        };
        self.writer.flush()?; // the record may still be in the write buffer
        self.reader.seek(SeekFrom::Start(loc.offset))?;
        match read_record(&mut (&self.reader).take(record_len(
            u32::try_from(key.len()).unwrap_or(0),
            loc.val_len,
        )))? {
            Some(Record {
                key: k,
                value: Some(v),
                ..
            }) if k == key => Ok(Some(v)),
            _ => Err(DbError::Corrupt(loc.offset)),
        }
    }

    /// Keys in unspecified order.
    pub fn keys(&self) -> impl Iterator<Item = &[u8]> {
        self.index.keys().map(Vec::as_slice)
    }

    /// Statistics.
    #[must_use]
    pub fn stats(&self) -> Stats {
        Stats {
            keys: self.index.len(),
            file_bytes: self.end,
            dead_bytes: self.dead_bytes,
        }
    }

    /// Flushes buffered writes and `fsync`s.
    ///
    /// # Errors
    /// I/O.
    pub fn flush(&mut self) -> Result<(), DbError> {
        self.writer.flush()?;
        self.writer.get_ref().sync_data()?;
        Ok(())
    }

    /// Rewrites the log with only live records. Time O(live data); needs free disk space for one
    /// copy of the live data.
    ///
    /// # Errors
    /// I/O or [`DbError::Corrupt`]. On error the original log is untouched.
    pub fn compact(&mut self) -> Result<(), DbError> {
        self.flush()?;
        let tmp = self.path.with_extension("compact");
        let mut out = BufWriter::new(File::create(&tmp)?);
        let mut keys: Vec<Vec<u8>> = self.index.keys().cloned().collect();
        keys.sort_unstable(); // deterministic output
        let mut new_index = HashMap::with_capacity(keys.len());
        let mut offset = 0u64;
        for k in keys {
            let v = self.get(&k)?.ok_or(DbError::Corrupt(0))?;
            let rec = encode(&k, Some(&v));
            out.write_all(&rec)?;
            new_index.insert(
                k,
                Loc {
                    offset,
                    val_len: u32::try_from(v.len()).unwrap_or(0),
                },
            );
            offset += rec.len() as u64;
        }
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        std::fs::rename(&tmp, &self.path)?; // atomic replace
        sync_dir(&self.path)?;
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&self.path)?;
        self.reader = file.try_clone()?;
        self.writer = BufWriter::new(file);
        self.index = new_index;
        self.end = offset;
        self.dead_bytes = 0;
        Ok(())
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        // Best effort: errors can't be reported from drop. Call `flush` to observe them.
        let _ = self.writer.flush();
    }
}
