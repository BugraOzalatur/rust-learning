# Limitations

**Status:** demonstration of production practices. Verified by the tests, a load run and a Docker
deployment on one machine (TESTING.md), but never run under real traffic or audited.

- **Accounts:** no email verification, password reset, MFA, account lockout or session listing.
  Registration reveals whether an email exists (409).
- **Rate limiting is per instance** and in memory; with N replicas the effective limit is N×.
- **TLS** must be terminated in front; the server speaks plain HTTP.
- **OpenAPI** is hand-written; a test checks paths and methods, not response schemas.
- **Queries are checked by tests, not at compile time** (no `sqlx::query!` offline metadata).
- **No audit log**, metrics endpoint or distributed tracing export (logs only; see
  `applications/metrics-collector` for Prometheus export).
- **No CORS** configuration: browser front-ends on other origins are blocked.
- **Migrations are forward-only.**
- **Search** is `ILIKE` on titles: fine for thousands of tasks per user, not for full-text search
  (use PostgreSQL `tsvector` or `applications/search-engine` ideas).
- **Admin features** are minimal (list users, promote via CLI).
- Measured on Apple M5 with Docker Desktop; Linux production numbers will differ.
