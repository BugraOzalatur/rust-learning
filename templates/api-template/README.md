# my-api (REST API template)

axum 0.8 + tokio. A notes CRUD API with the cross-cutting pieces every service needs.

```bash
cp -r templates/api-template ../my-api && cd ../my-api
cargo test
APP_ADDR=127.0.0.1:3000 RUST_LOG=info cargo run
curl -s -XPOST localhost:3000/notes -H 'content-type: application/json' -d '{"title":"hi"}'
```

| Concern | Where | Notes |
|---|---|---|
| Routing | `lib.rs::router` | axum 0.8 path syntax `/notes/{id}` |
| Errors → HTTP | `error.rs` | One enum; internal details logged, never returned |
| Validation | `NewNote::validate`, `deny_unknown_fields` | 422 with per-field messages; typos rejected |
| Body size limit | `RequestBodyLimitLayer` (64 KiB) | 413 before reading the whole body |
| Request timeout | `TimeoutLayer` (10 s → 503) | Every request has a deadline |
| Pagination | `Page` | Default 20, capped at 100 |
| Logging | `tracing` + `TraceLayer`; `RUST_LOG` | Structured, per-request spans |
| Graceful shutdown | `shutdown_signal` | Ctrl-C / SIGTERM; in-flight requests finish |
| Tests | `tests/api.rs` | In-process via `tower::ServiceExt::oneshot` |

Next steps for production: replace the in-memory store with a database pool (see the
microservice template and `docs/21-databases`), add authentication, rate limiting and metrics.
