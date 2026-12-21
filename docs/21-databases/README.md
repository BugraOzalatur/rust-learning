# Databases

## Choosing an access layer

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Style | Status |
|---|---|---|---|
| `sqlx` | 0.8.6 used (0.9.1 released) | Async, raw SQL, optional compile-time checked queries | *used here* (rest-api, job-queue) |
| `rusqlite` | 0.44.0 | Sync SQLite, raw SQL, bundled SQLite | *used here* (bookmarks) |
| `diesel` | 2.4.1 | Sync ORM/query builder, schema in Rust types | orientation |
| `sea-orm` | 2.0.4 | Async ORM on top of sqlx | orientation |
| `redis` | 1.8.5 (2.0 in release candidates) | Redis client | orientation |

Recommendation: start with SQL you can read (sqlx or rusqlite). Add a query builder or ORM when
dynamic queries or a large schema make raw SQL a burden.

## Projects in this repository

| Project | Shows |
|---|---|
| [`applications/rest-api`](../../applications/rest-api) | PostgreSQL pool with acquire timeout, migrations, ownership in every `WHERE`, optimistic locking with a version column, keyset pagination |
| [`applications/job-queue`](../../applications/job-queue) | `FOR UPDATE SKIP LOCKED` work claiming, fencing tokens, partial indexes, CHECK constraints for state invariants, `LISTEN/NOTIFY` |
| [`applications/bookmarks`](../../applications/bookmarks) | SQLite with migrations, transactions and FTS5 full-text search |
| [`applications/kvdb`](../../applications/kvdb) | How storage engines work: an append-only log, checksums, crash recovery, compaction |

## Engineering rules

1. **Bind every parameter.** Never `format!` SQL from input. Escape `LIKE` metacharacters too.
2. **Let the database enforce invariants:** `NOT NULL`, `UNIQUE`, foreign keys, `CHECK`.
   job-queue's CHECK makes "running ⇔ has a lease" impossible to violate from any code path.
3. **Transactions around multi-statement changes;** keep them short; never hold one across a
   network call to another service.
4. **Pool limits and acquire timeouts.** An exhausted pool should fail fast with 503, not queue
   requests indefinitely.
5. **Migrations** versioned in the repository, applied once per deploy by a dedicated step.
6. **Test against the real database** (Testcontainers; [Testing](../17-testing/README.md)): locking,
   isolation and constraint behaviour can't be mocked.
7. **Index for the queries you run;** check with `EXPLAIN`. Partial indexes keep queue tables fast
   (job-queue's claim index covers only `queued` rows).

## Pitfalls

- Async runtime starvation from synchronous drivers: run rusqlite calls in `spawn_blocking`.
- N+1 queries hidden behind loops.
- Two crates linking different versions of a native library: in this repository, sqlx 0.8's
  optional SQLite driver and rusqlite both declare `links = "sqlite3"`, which is why the PostgreSQL
  apps are standalone workspaces (DECISIONS.md D-026).
