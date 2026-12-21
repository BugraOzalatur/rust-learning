# Security

## Threat model (summary)

Assets: user accounts, task data, the database credentials. Adversaries: anonymous internet clients
(credential stuffing, enumeration, injection, resource exhaustion) and authenticated users trying
to reach other users' data or admin functions. Out of scope: a compromised host or database server.

## Controls

| Threat | Control | Evidence |
|---|---|---|
| Password theft from a DB leak | Argon2id (19 MiB, t = 2), per-password random salt, PHC format | unit test; `$argon2id$` prefix |
| Token theft from a DB leak | Only SHA-256 of tokens stored; tokens are 256-bit random | test reads `sessions` and compares |
| Brute force / credential stuffing | Per-IP limit on login and register (default 10/min) on top of the global per-IP limit | test: 4th attempt → 429 + `Retry-After` |
| User enumeration via login | Same 401 for unknown email and wrong password; dummy-hash verification equalises timing | test: both give 401 |
| User enumeration via register | **Not prevented**: 409 reveals a registered email (inherent to unique sign-up without email confirmation); rate limited | documented |
| SQL injection | Every value is a bound parameter; `LIKE` metacharacters escaped | test: `' OR 1=1 --` returns nothing |
| Broken object-level authorization (IDOR) | Ownership in every `WHERE`; others' tasks → 404 | test: GET/PATCH/DELETE as another user |
| Privilege escalation | Role only changeable via the `promote` CLI; unknown body fields rejected (no mass assignment) | tests: 403 for users; `owner_id` in body → 400 |
| Session misuse | Expiry enforced in SQL; logout revokes; cascade on user deletion | tests: expired → 401, logout → 401 |
| Resource exhaustion | 64 KiB body limit, request timeout, pool acquire timeout, bounded hashing concurrency, bounded rate-limit table, validated `limit` and `offset` | tests: 413, 422 |
| Information leakage | Generic 500 body; cause chain only in logs; `Secret` hides `DATABASE_URL` in `Debug`; logs carry path but not query, headers or bodies | Docker run: 0 log lines with token, password or DB secret |
| Lost updates | Optional optimistic locking → 409 | test |
| Container | Distroless, non-root (65532), no shell; no secrets in layers (`docker history` checked) | DEPLOYMENT.md |
| Supply chain | `cargo deny check` (advisories, licenses, bans, sources) with the handbook policy plus one crate-scoped data-license exception | VERIFICATION.md |

## Operational requirements

- Terminate TLS in front of the service (load balancer or ingress). The app speaks plain HTTP.
- Set `TRUST_FORWARDED_FOR=true` **only** behind a proxy that appends `X-Forwarded-For`; otherwise clients can spoof their IP and dodge rate limits.
- Use `sslmode=verify-full` in `DATABASE_URL` for a remote database. The image includes rustls with WebPKI roots.
- Provide `DATABASE_URL` from a secret store, never from a committed file. `compose.yaml` holds a local-only placeholder.
- Rotate sessions by deleting rows: `DELETE FROM sessions WHERE user_id = …` signs a user out everywhere.

## Not implemented

Email verification, password reset, MFA, account lockout, audit log, CSRF (not needed for
bearer-token APIs without cookies), CORS configuration (no browser origin is allowed by default).
