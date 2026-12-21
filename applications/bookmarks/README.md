# bookmarks (intermediate): SQLite

```bash
cargo run -q -p bookmarks -- add https://sqlite.org/fts5.html --title "SQLite FTS5" -t db -t docs
cargo run -q -p bookmarks -- search fts5
cargo run -q -p bookmarks -- list --tag docs
```

| Topic | Where |
|---|---|
| Versioned migrations with `PRAGMA user_version`, one transaction each; refusing a newer schema | `migrate` |
| Constraints in the schema (`UNIQUE`, `CHECK`, FKs + `ON DELETE CASCADE`); `PRAGMA foreign_keys = ON` per connection | `MIGRATIONS`, `Store::init` |
| Multi-statement writes in a transaction; rollback on drop | `Store::add`, `Store::remove` |
| `INSERT ... ON CONFLICT DO NOTHING` + affected-row count instead of check-then-insert races | `Store::add` |
| Bound parameters everywhere (SQL injection test stores `'); DROP TABLE` literally) | tests |
| FTS5 external-content index with sync triggers; quoting user text for FTS query syntax | migration 2, `fts_query` |
| WAL mode, busy timeout, cached prepared statements | `Store::open`, `Store::query` |

Dependency: `rusqlite` with `bundled` (compiles SQLite from source: no system library needed,
same SQLite version everywhere). Version 0.44.0: releases before 0.41 bundle a SQLite affected by
RUSTSEC-2026-0459, which `cargo deny` caught; upgrading raised the workspace MSRV to 1.89 (DECISIONS.md D-023).

Not covered: concurrency across processes beyond SQLite's locking; async (use `tokio::task::spawn_blocking`
around rusqlite, or `sqlx` for async SQLite/PostgreSQL; the production API uses PostgreSQL).
`Store::query` loads tags with one query per bookmark (N+1), fine for a personal tool but not for large result sets.
