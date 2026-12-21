# Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| Exits at start: `cannot connect to the database` | Wrong `DATABASE_URL`, DB not up, network or TLS | Check the URL (the password is never logged), `pg_isready`, `sslmode` |
| `/health/ready` 503 `database unavailable`, `/health/live` 200 | DB unreachable or slower than 1 s | Check the database; instances stay alive and recover on their own |
| `/health/ready` 503 `shutting down` | SIGTERM received; draining | Expected during deploys |
| Many 503 `unavailable` under load | Pool exhausted (`DB_ACQUIRE_TIMEOUT_SECS`) or request timeout | Raise `DB_MAX_CONNECTIONS` (within PostgreSQL limits), look for slow queries (`pg_stat_statements`) |
| 429 for everyone behind a proxy | All clients share the proxy's IP | `TRUST_FORWARDED_FOR=true` (only if the proxy appends `X-Forwarded-For`) |
| 429 on login during tests | Auth limit (10/min per IP by default) | Raise `AUTH_RATE_LIMIT_PER_MIN` for test environments |
| Logins slow, CPU high | Argon2 working as intended under a burst | Scale out, or raise `PASSWORD_HASH_CONCURRENCY` if memory allows |
| 401 right after deploy | `SESSION_TTL_HOURS` lowered, or sessions deleted | Users log in again; sessions are database rows |
| 409 on PATCH | `expected_version` is stale | Reload the task and reapply the change |
| `migration ... was previously applied but has been modified` | An applied migration file was edited | Never edit applied migrations; add a new one |
| Container `unhealthy` | Process not answering on `BIND` | `docker logs`; check `BIND` and the port |
| A 500 response | Unexpected error | Find the `request_id` from the response header in the logs: the cause chain is there |
| `cargo test` fails with `start postgres` | Docker not running | Start Docker, or `SKIP_DOCKER_TESTS=1` |
