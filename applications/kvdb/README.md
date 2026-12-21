# kvdb (advanced): persistent key-value store

A log-structured store in the style of Bitcask: an append-only data file plus an in-memory hash index.

```bash
cargo run -q -p kvdb -- put greeting hello
cargo run -q -p kvdb -- get greeting
cargo run -q -p kvdb -- stats && cargo run -q -p kvdb -- compact
cargo run -q --release -p kvdb -- bench 200000
```

## Design

```text
data file:  [crc|klen|vlen|key|value][crc|klen|vlen|key|value]...   (append only)
index:      HashMap<key, (offset, vlen)>                            (in memory, rebuilt on open)
delete:     record with vlen = u32::MAX (tombstone)
```

| Operation | Time | I/O |
|---|---|---|
| `put` / `delete` | O(1) amortized (hash insert) | 1 append (+ `fsync` with `Sync::Always`) |
| `get` | O(1) | 1 seek + 1 read of exactly one record; checksum verified |
| `open` | O(file size) | sequential scan |
| `compact` | O(live data) | write live data once, `fsync`, rename, `fsync` directory |

**Memory:** the index holds every live key plus 16 bytes, so the key set must fit in RAM; values stay on disk.
**Disk:** grows with every write until `compact`; `stats` reports reclaimable bytes.

## Failure modes

| Event | Result |
|---|---|
| Crash or power loss mid-write | Recovery stops at the first incomplete or checksum-failing record and truncates the tail. Earlier records are intact. Tested by truncating the log at every byte of the last record |
| Bit flip in an old record (before open) | Recovery stops there: **later records are lost too** (Bitcask-style logs have no resynchronization). Tested |
| Corruption after open | `get` re-verifies the checksum and returns `Corrupt(offset)` instead of bad data. Tested |
| Corrupted length field | Lengths are validated before allocating, so no giant allocation. Tested with a 4 GiB claim |
| Crash during compaction | Old file intact until the atomic rename; a leftover `.compact` is deleted on open. Tested |
| Two processes on one file | **Not protected** (no file lock). Don't do it |
| Writes with `Sync::Never` | Recent writes can be lost on power failure; never corrupted |

## Measurements

Apple M5, macOS 26, rustc 1.100.1, `--release`, `kvdb bench`, 100-byte values, keys `key-NNNNNNNN`, single run:

| Mode | put | get | reopen |
|---|---|---|---|
| `Sync::Never`, 200 000 keys | 1 821 085 ops/s | 907 593 ops/s | 50.9 ms (200 000 records) |
| `Sync::Always`, 2 000 keys | 259 ops/s | 776 875 ops/s | 0.65 ms |

Durable writes are about 7 000× slower here. On Apple platforms, Rust's `File::sync_data` is
implemented with `fcntl(F_FULLFSYNC)` (verified in `library/std/src/sys/fs/unix.rs`, an
implementation detail), which also flushes the drive's write cache. On Linux, `fdatasync` is used
and numbers differ. This is why databases batch commits (group commit): one `fsync` covers many writes.
These numbers come from one machine and a single run; re-measure before relying on them.

## Testing

Model-based property test: random sequences of put/delete/reopen/compact must match a `HashMap`,
and the dead-byte accounting after the run must equal a fresh scan. Plus the crash and corruption
tests listed above. The CRC-32 implementation is checked against the standard check value
(`"123456789"` → `0xCBF43926`).

Not covered: range scans (would need a sorted index or an LSM tree), concurrent readers,
hint files for faster startup, file locking.
