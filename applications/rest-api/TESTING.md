# Testing

```bash
cargo test                          # 8 unit + 8 integration tests; integration tests start PostgreSQL 17 via Docker
SKIP_DOCKER_TESTS=1 cargo test      # explicit opt-out on machines without Docker (prints a notice per test)
cargo run --release --example load  # load measurement (PERFORMANCE.md)
```

## What is covered

| Test | Proves |
|---|---|
| unit: tokens, passwords | 256-bit random tokens; SHA-256 against the FIPS 180-2 "abc" vector; Argon2id round trip; malformed PHC rejected |
| unit: rate limiter | Refill and `Retry-After` math; bounded client table |
| unit: cursor, LIKE escaping, email shapes, secret redaction | Edge cases without a database |
| `openapi_documents_exactly_the_routes` | Every routed (method, path) is in `openapi.json` and vice versa |
| `auth_flow` | Register, case-insensitive duplicate (409), all field errors at once (422), identical 401s, tokens hashed at rest, logout revokes, expiry enforced |
| `tasks_crud_ownership_and_optimistic_locking` | Other users get 404 for GET/PATCH/DELETE; partial update; stale `expected_version` → 409; `null` clears; invalid UUID → 400 |
| `pagination_filtering_and_literal_search` | 25 rows over 3 pages with no duplicates or gaps, in order; `%` matched literally; SQL injection string is inert; date and status filters; bad parameters → 422 or 400 |
| `malformed_input_errors_and_request_ids` | 400 for bad JSON and unknown fields; 413 with the JSON error shape; JSON 404 fallback; request id generated and propagated |
| `admin_endpoints_require_the_admin_role` | 403, then 200 after `promote` |
| `auth_endpoints_are_rate_limited` | 4th login in a minute → 429 with `Retry-After`; probes are not limited |
| `readiness_follows_shutdown_and_database` | Readiness 503 when draining and when PostgreSQL is stopped (answers in < 4 s); liveness stays 200 |

Tests use a real PostgreSQL rather than mocks: SQL, constraints, indexes and transactions are
exercised exactly as in production. Each test gets its own container, so tests are isolated and run in parallel.

## Bug found by the tests

The 64 KiB body limit surfaced through axum's JSON extractor and was reported as `400 invalid_body`.
It now keeps its 413 status with a `payload_too_large` code; the test is the regression guard.

## Verification record (2026-12-13)

| Check | Result |
|---|---|
| `cargo fmt -- --check`; `cargo clippy --all-targets -- -D warnings` | OK |
| `cargo test` (Docker, PostgreSQL 17-alpine), 3 consecutive runs | 16 passed each time |
| `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` | OK |
| `cargo +1.89 check --all-targets --locked` | OK |
| `cargo deny check` (this directory's `deny.toml`) | advisories, bans, licenses, sources OK |
| `docker build` + `docker compose up` | healthy; register → login → create → list via curl; JSON logs carry the request id; no secrets in logs |
| `docker compose stop api` | exit 0, drain logged |

## Not covered

Load beyond one machine, chaos testing (network partitions), migrations rolled back, schema
validation of responses against `openapi.json` (only paths and methods are checked), fuzzing of the
JSON inputs.
