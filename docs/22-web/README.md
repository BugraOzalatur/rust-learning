# Web Development

## Backend

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Notes | Status |
|---|---|---|---|
| `axum` | 0.8.9 | Tower-based; extractors; the Tokio team's framework | *used here* |
| `tower-http` | 0.7.1 | Middleware: timeouts, limits, tracing, request ids | *used here* |
| `actix-web` | 4.23.0 | Own actor-inspired runtime model, mature | orientation |

Backend architecture, security and operations are covered by the production application
[`applications/rest-api`](../../applications/rest-api) and the templates `api-template` and
`microservice-template` ([templates](../../templates/README.md)): typed extractors, validation,
error mapping to JSON with stable codes, auth with Argon2id, rate limiting, OpenAPI, request ids,
health probes, graceful shutdown, Docker.

## Frontend (WASM)

Rust UI frameworks compile to WebAssembly and render in the browser:

| Crate | Version (stable) | Model | Status |
|---|---|---|---|
| `leptos` | 0.8.23 | Fine-grained reactivity, SSR + hydration | orientation |
| `dioxus` | 0.7.10 | React-like, also targets desktop and mobile | orientation |
| `yew` | 0.23.0 | Component model with a virtual DOM | orientation |

They're credible for teams that want one language end to end. Trade-offs: bigger initial
downloads than hand-written JS for small pages, smaller ecosystems of UI components, and slower
iteration than JS tooling. The WASM basics are in [WebAssembly](../26-wasm/README.md).

## Engineering rules for web backends

1. Validate at the edge into typed requests; reject unknown fields.
2. One error type mapped to HTTP responses in one place; never leak internal errors.
3. Limits: body size, request timeout, concurrency, pagination.
4. Authentication in an extractor or middleware, authorization checked per object.
5. Observability from day one: request ids, structured logs, latency histograms ([Production](../30-production/README.md)).
6. Test through HTTP against a real database.
