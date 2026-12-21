# Security

## Threat model

Assets: job payloads and results (may contain business data), the ability to run work, database
credentials. Adversaries: callers on the network reaching the API; a malicious or buggy job
submitter; compromised handlers are out of scope (they run with the worker's privileges).

| Threat | Control |
|---|---|
| Unauthorized submission or inspection | `API_TOKEN` bearer check on `/v1/*`, compared as SHA-256 digests in constant time (aws-lc-rs) so neither content nor length leaks |
| Token in logs | Logs record method, path, status, latency, request id; never headers, query strings or bodies |
| SQL injection | Bound parameters everywhere; the only interpolated values are compile-time constants |
| Oversized or hostile payloads | 256 KiB body limit (413); names validated by pattern in Rust and by CHECK constraints in SQL; unknown fields rejected |
| Resource exhaustion through jobs | Bounded slots per worker, per-attempt timeout, `max_attempts` ≤ 100, backoff; dead letters instead of infinite retry |
| Poison jobs crashing workers | Attempts are counted at claim time, so a job that kills its worker each time is dead-lettered after `max_attempts` |
| Duplicate execution with side effects | Documented at-least-once semantics; stable `ctx.id` for downstream idempotency keys |
| Information leakage in errors | Generic 500 body; detail in logs only; `DATABASE_URL` and `API_TOKEN` hidden from `--help` and `Debug` |
| Metric label injection | Queue names restricted to `[a-z0-9_-]` by a CHECK constraint, so label values need no escaping |
| Container | Distroless, non-root (65532), no shell, no secrets in layers |
| Supply chain | `cargo deny check` with the handbook policy |

## Requirements for operators

- Set `API_TOKEN` (from a secret store) unless the API is reachable only by trusted services;
  terminate TLS in front of it.
- Keep `/metrics` and worker ports internal: they reveal queue names and volumes.
- Payloads and results are stored in plain text in PostgreSQL. Don't put secrets in payloads; pass
  references (an id the handler resolves with its own credentials).
- Use `sslmode=verify-full` for a remote database.

## Not implemented

Per-client tokens and scopes, per-queue authorization, payload encryption at rest, audit log, rate limiting.
