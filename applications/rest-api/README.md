# rest-api: production application A

A task-management REST API: axum 0.8, PostgreSQL 17 (sqlx 0.8), opaque bearer tokens with
Argon2id passwords, validation, keyset pagination, filtering, per-IP rate limiting, request ids,
JSON logs, timeouts, health and readiness probes, graceful shutdown, OpenAPI 3.1, and a 23 MB
distroless image.

**Status: a demonstration of production practices, verified as listed in [TESTING.md](TESTING.md).**
It has not run under real traffic, so read [LIMITATIONS.md](LIMITATIONS.md) before reusing it.

```bash
docker compose up --build                       # PostgreSQL + API on http://localhost:8080
curl -s localhost:8080/health/ready
curl -s -XPOST localhost:8080/v1/auth/register -H 'content-type: application/json' \
     -d '{"email":"me@example.com","password":"correct horse battery"}'
TOKEN=$(curl -s -XPOST localhost:8080/v1/auth/login -H 'content-type: application/json' \
     -d '{"email":"me@example.com","password":"correct horse battery"}' | jq -r .token)
curl -s -XPOST localhost:8080/v1/tasks -H "authorization: Bearer $TOKEN" \
     -H 'content-type: application/json' -d '{"title":"First task","due_date":"2027-01-31"}'
curl -s "localhost:8080/v1/tasks?status=todo&limit=10" -H "authorization: Bearer $TOKEN"
```

This directory is a **standalone Cargo workspace** with its own `Cargo.lock` and `deny.toml`
(see [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) §1). Build and test it from here:

```bash
cargo test                      # needs Docker (testcontainers); SKIP_DOCKER_TESTS=1 to opt out
cargo run -- serve              # needs DATABASE_URL
cargo run --release --example load
```

| Document | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Modules, request path, data model, middleware order |
| [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md) | Why sqlx 0.8, opaque tokens, keyset pagination, hand-written OpenAPI, … |
| [API.md](API.md) | Endpoints, error format, pagination, examples ([`openapi.json`](openapi.json) is the contract) |
| [SECURITY.md](SECURITY.md) | Threat model and the controls in place |
| [PERFORMANCE.md](PERFORMANCE.md) | Measured throughput and latency, capacity notes |
| [DEPLOYMENT.md](DEPLOYMENT.md) | Image, configuration, migrations, probes, shutdown |
| [TESTING.md](TESTING.md) | What is tested and how; verification record |
| [TROUBLESHOOTING.md](TROUBLESHOOTING.md) | Symptoms → causes → fixes |
| [LIMITATIONS.md](LIMITATIONS.md) | What this does not do |
