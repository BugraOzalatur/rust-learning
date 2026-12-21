# todo-cli: beginner reference application

A small but carefully engineered CLI task manager. It shows how to structure even a tiny Rust
application so it is testable, robust against bad input and honest about failures.

## Usage

```bash
cargo run -p todo-cli -- add "write the handbook"
cargo run -p todo-cli -- list --pending
cargo run -p todo-cli -- done 1
cargo run -p todo-cli -- rm 1
cargo run -p todo-cli -- clear-done
TODO_FILE=/tmp/t.json cargo run -p todo-cli -- list    # or: --file /tmp/t.json
```

## Design

| Concern | Choice | Why |
|---|---|---|
| Structure | `lib.rs` (logic) + thin `main.rs` (args, exit codes) | Logic is unit-testable without spawning processes |
| Domain | `model.rs`: pure, no I/O | Deterministic tests, property tests |
| Persistence | `store.rs`: JSON, write to temp → `sync_all` → `rename` | A crash never leaves a half-written file |
| Errors | `TodoError` (thiserror) → `ErrorKind` from `crates/error-handling` | One mapping to `sysexits` exit codes |
| IDs | Monotonic `next_id`, never reused; `checked_add` | Old references never point to a new task; no wraparound |
| Input limits | Title ≤ 200 **characters**, non-blank, trimmed | Bounded file growth |
| Corrupt file | Reported (exit 65), **never overwritten** | Preserves user data |

Exit codes: 0 ok, 65 invalid input or corrupt file, 66 task not found, 75 I/O unavailable.

## Tests

```bash
cargo test -p todo-cli
```

- Unit tests: model rules and store round-trips (in a temp dir).
- `tests/cli.rs`: runs the real binary end to end, including exit codes.
- `tests/properties.rs` (proptest): ids are strictly increasing, insertion order is kept and titles
  stay valid for any sequence of operations; JSON round-trips any Unicode titles.

## Limitations

- No file locking: two concurrent invocations can lose an update (last writer wins).
- The parent directory is not fsynced after `rename`, so on power loss the rename itself may not
  be durable (the file is still never torn).
- Loads and rewrites the whole file on each command (O(n)). That's fine for personal use, but
  not for large lists.
