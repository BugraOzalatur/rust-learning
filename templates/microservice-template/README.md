# my-service (microservice template)

Everything a containerized HTTP service needs operationally, around one sample route.

```bash
cp -r templates/microservice-template ../my-service && cd ../my-service
cargo test
APP_ADDR=127.0.0.1:8080 cargo run
docker compose up --build        # container with healthcheck
```

| Concern | Implementation |
|---|---|
| Configuration | `config.rs`: typed, validated once at startup; errors name the variable; exit 78 |
| Liveness `/health` | Process is up. Never checks dependencies (avoids restart storms) |
| Readiness `/ready` | 503 once shutdown starts, so the load balancer drains this instance |
| Request ids | `x-request-id` generated (or kept from the client) and echoed on the response |
| Limits | 1 MiB body limit; per-request timeout → 503 |
| Graceful shutdown | SIGTERM/Ctrl-C → readiness off → drain → **bounded** by `APP_SHUTDOWN_GRACE_SECS` |
| Logging | `tracing`, level via `RUST_LOG` |
| Container | Multi-stage build; distroless runtime; non-root; `HEALTHCHECK` via `my-service healthcheck` |
| Compose | Localhost-only port, read-only FS, `no-new-privileges`, `stop_grace_period` > app grace |

Environment variables: see `.env.example`.
