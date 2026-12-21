# Design decisions

## 1. Standalone workspace
sqlx 0.8 declares an *optional* `libsqlite3-sys` 0.30. The handbook's root workspace uses rusqlite
with `libsqlite3-sys` 0.41 (needed for RUSTSEC-2026-0459). Cargo checks `links` conflicts across
optional dependencies too, so the two cannot share a lockfile. A separate workspace (own
`Cargo.lock`, `deny.toml`, CI job) is also how a real service repository looks. Handbook D-026.

## 2. sqlx 0.8 with runtime queries
sqlx 0.9.1 requires Rust 1.94; this project keeps MSRV 1.89 (verified with `cargo +1.89 check`).
Queries use `query_as` with bound parameters, not the compile-time-checked `query!` macros:
those need a live database or committed offline metadata at build time. The trade-off is that SQL
typos surface in tests, not at compile time. Every query runs in the integration tests.

## 3. Opaque tokens, not JWTs
A login returns 32 random bytes (`tsk_` + hex). Only their SHA-256 is stored. This gives:
- instant revocation (logout deletes the row; deleting a user cascades);
- no algorithm, key-rotation or `alg: none` pitfalls;
- the token is unusable if the database leaks.

The cost is one indexed lookup per request; at the measured rates this is not the bottleneck.
JWTs pay off when many services must verify tokens without a shared store.

## 4. Argon2id defaults, bounded and off the runtime
OWASP-recommended parameters (m = 19 MiB, t = 2, p = 1; the argon2 crate's defaults). Hashing takes
roughly 15–17 ms of CPU here (derived from the measured login throughput; PERFORMANCE.md), so it runs
on the blocking pool behind a semaphore; otherwise a login burst would
stall every other request and could exhaust memory. A login for an unknown email verifies against a
dummy hash, so its timing matches a wrong password.

## 5. Keyset pagination
`ORDER BY created_at DESC, id DESC` with the cursor `(created_at, id)` of the last row. Unlike
`OFFSET`, the cost doesn't grow with page depth, and concurrent inserts don't shift pages (no
duplicates or gaps; tested across 3 pages). The cursor is opaque but not signed: tampering only
moves the position within the caller's own rows, because the owner filter always applies.

## 6. 404 instead of 403 for other users' tasks
Ownership is part of each query's `WHERE` clause. A task owned by someone else is indistinguishable
from a missing one, so ids can't be probed. 403 is used only for role checks (`/v1/admin/*`).

## 7. Optimistic locking
`PATCH` accepts `expected_version`; a mismatch gives 409. It's optional, so simple clients still work.
Clients that edit what they displayed should send it.

## 8. Hand-written OpenAPI, checked against the router
`openapi.json` is written spec-first; a test asserts that its operations match `ROUTES` exactly.
A code-generated spec (utoipa) needs annotations on every handler and type; the hand-written one
documents intent (formats, limits, error codes) at the price of keeping it in sync, which the test
enforces for paths and methods. Schemas are not checked automatically: see LIMITATIONS.

## 9. Liveness never checks the database
A database outage should mark instances not ready (stop traffic), not dead (restart loops).
`/health/live` is static; `/health/ready` pings the database with a 1 s timeout and turns 503 during shutdown.

## 10. Migrations at startup, or as a separate step
`RUN_MIGRATIONS=true` (default) suits single-instance deployments. With several replicas, run
`rest-api migrate` as a deploy step and set `RUN_MIGRATIONS=false`. sqlx takes a PostgreSQL
advisory lock while migrating, so concurrent runs don't corrupt state, but a separate step keeps
startup fast and failures visible.

## 11. In-memory rate limiting
Per-instance token buckets with a bounded table. With N replicas the effective limit is N× the
configured one. A shared store (Redis) or the edge proxy should own global limits. This layer is a
safety net against bursts and brute force that works without extra infrastructure.
