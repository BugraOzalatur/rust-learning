# Systems Programming

## Scope

Programs close to the OS: storage engines, file tools, daemons, CLIs, process supervisors, FFI
layers. Rust's value here: C-level control over memory layout and system calls, with safety by
default, and `unsafe` confined to small, auditable places.

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Role | Status |
|---|---|---|---|
| `std::fs`, `std::process`, `std::os::unix` | std | Files, processes, Unix-specific extensions | *used here* |
| `rustix` | 1.1.6 | Safe, low-level syscall bindings (no libc needed on Linux) | orientation |
| `nix` | 0.32.0 | Safe wrappers over libc for Unix APIs | orientation |
| `libc` | — | Raw C declarations; the base layer | orientation |
| `cc` | 1.14.0 | Compile C code in `build.rs` | *used here* (examples/ffi) |
| `tempfile` | 3.27.0 | Safe temporary files and directories | *used here* |

## Projects in this repository

| Project | Shows |
|---|---|
| [`applications/kvdb`](../../applications/kvdb) | Append-only log, CRC32 checksums, recovery that truncates a torn tail, compaction with atomic rename, `fsync` policy |
| [`applications/dataproc`](../../applications/dataproc) | Streaming I/O with bounded memory, atomic output with file + directory fsync |
| [`applications/file-organizer`](../../applications/file-organizer) | Filesystem operations with dry-run, no-overwrite and undo |
| [`examples/ffi`](../../examples/ffi) | Calling C from Rust and Rust from C: strings, buffers, callbacks, opaque handles ([Interoperability](../32-interoperability/README.md)) |
| [`examples/unsafe-rust`](../../examples/unsafe-rust) | Sound unsafe abstractions verified with Miri ([Unsafe](../11-unsafe-rust/README.md)) |
| [`experiments/memory-layout`](../../experiments/memory-layout) | What layout is guaranteed and what isn't |

## Engineering rules

1. **Durability is explicit.** `write` returns before data is on disk. `File::sync_all` for data,
   fsync the directory after a rename (Linux), and document the crash-consistency guarantee (kvdb
   documents exactly what a crash can lose).
2. **Atomic replacement:** temporary file in the same directory + rename. Never truncate in place.
3. **Errors carry context:** which path, which operation. `io::Error` alone says "No such file".
4. **Portability:** `std::os::unix`/`windows` behind `cfg`; test on each OS in CI.
5. **Signals:** handle SIGTERM/SIGINT for cleanup, but design for SIGKILL.
6. **Keep `unsafe` small,** documented and Miri-tested; prefer `rustix`/`nix` over raw `libc`.
