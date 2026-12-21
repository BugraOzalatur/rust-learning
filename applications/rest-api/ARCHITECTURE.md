# Architecture

## Modules

| Module | Responsibility |
|---|---|
| `main.rs` | CLI: `serve`, `migrate`, `promote <email>`, `healthcheck`; logging setup |
| `lib.rs` | `AppState`, `build_state` (pool + migrations), `router` (middleware stack), `serve` (signals, drain) |
| `config.rs` | Flags/env (`clap`), `Secret` wrapper that never prints |
| `error.rs` | `ApiError` → status code + JSON body; `Validator` collects all field errors |
| `auth.rs` | Argon2id hashing on the blocking pool behind a semaphore; token generation and hashing; `AuthUser` extractor |
| `rate_limit.rs` | Per-IP token buckets with a bounded table |
| `routes/` | Handlers: `auth`, `tasks`, `admin`, `health` |
| `migrations/` | SQL, embedded with `sqlx::migrate!` |

Handlers use SQL directly through the pool. There is no repository trait: there is one database
and no second implementation (AGENTS.md rule 14). The tests use a real PostgreSQL instead of mocks.

## Request path

```text
TCP ─▶ SetRequestId (x-request-id: keep or generate UUID)
     ─▶ Trace (span: method, path, request_id; logs status + latency)
     ─▶ PropagateRequestId (copy id to the response)
     ─▶ Timeout (503 after REQUEST_TIMEOUT_SECS)
     ─▶ DefaultBodyLimit (64 KiB → 413)
     ─▶ /v1/*: per-IP token bucket (429 + Retry-After)
          ─▶ /v1/auth/{login,register}: stricter per-IP bucket
          ─▶ AuthUser extractor (Bearer → SHA-256 → sessions JOIN users, expiry checked in SQL)
          ─▶ handler: validate → query (ownership in WHERE) → JSON
     ─▶ /health/*, /openapi.json: no rate limit, no auth
```

The layers are added innermost first in `router()`; the last `.layer` call is the outermost.

## Data model

```text
users(id uuid PK, email text, password_hash text, role user|admin, created_at)
   unique index on lower(email)
sessions(token_hash text PK, user_id → users ON DELETE CASCADE, expires_at, created_at)
tasks(id uuid PK, owner_id → users ON DELETE CASCADE, title 1–200, description ≤ 5000,
      status todo|doing|done, due_date date?, version int, created_at, updated_at)
   index (owner_id, created_at DESC, id DESC) — serves the list query and its keyset cursor
```

The CHECK constraints repeat the application's validation, so the database rejects invalid
rows even if a bug or a manual change bypasses the API.

## Concurrency model

- One Tokio multi-threaded runtime. Handlers never block it: Argon2 runs in `spawn_blocking`,
  bounded by `PASSWORD_HASH_CONCURRENCY` (each run uses ~19 MiB of memory).
- Database concurrency is bounded by the pool (`DB_MAX_CONNECTIONS`). Waiting longer than
  `DB_ACQUIRE_TIMEOUT_SECS` gives 503, not an unbounded queue.
- Shared state is immutable or atomic, except the rate-limit tables (a `std::sync::Mutex` never held
  across `.await`).
- Lost updates are prevented with optimistic locking (`version`, `expected_version` → 409), not row locks.

## Shutdown sequence

SIGTERM or Ctrl-C → readiness returns 503 (load balancers stop sending) → the server stops accepting
→ in-flight requests finish, for at most `SHUTDOWN_GRACE_SECS` → the pool closes → exit 0.
Verified with `docker compose stop`: exit code 0, logs `shutdown requested: draining` then `stopped`.
