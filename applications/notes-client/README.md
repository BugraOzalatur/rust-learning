# notes-client (intermediate): REST API client

A typed client for the notes API of [`templates/api-template`](../../templates/api-template).

```bash
(cd templates/api-template && cargo run) &                 # server on 127.0.0.1:3000
cargo run -q -p notes-client -- create "first note" "hello"
cargo run -q -p notes-client -- list
```

| Concern | Implementation |
|---|---|
| Timeouts | `connect_timeout` and total `timeout` on the shared `reqwest::Client` |
| Retries | Only `GET/HEAD/PUT/DELETE`; on connect errors, timeouts, 5xx, 429; exponential backoff + jitter; attempt budget |
| `POST` | Never retried automatically: after a timeout the note may already exist. (A server-side `Idempotency-Key` would make it safe to retry.) |
| `Retry-After` | Honoured (delta-seconds), capped by our own maximum |
| Typed errors | `NotFound`, `Validation(fields)` from the server's 422 body, `Rejected`, `Unavailable{attempts,last}`, `Decode` |
| Connection reuse | One `reqwest::Client` (connection pool), cheap to clone |
| TLS | rustls; no system OpenSSL (DECISIONS.md D-024) |

Tests run an in-process axum server implementing the same contract with fault injection
(503 bursts, 429 + `Retry-After`, slow responses, closed port) and assert the exact number of
requests the server saw: GET retried through two 503s = 3 hits; POST under a 503 = exactly 1 hit.

Not covered: authentication headers, pagination (the template API has none), circuit breaking
(see `patterns/behavioral/src/state.rs`).
