# API

The machine-readable contract is [`openapi.json`](openapi.json) (OpenAPI 3.1, also served at
`GET /openapi.json`). This page summarises it.

## Conventions

- JSON in and out; request bodies reject unknown fields (`400`), so clients can't set `owner_id`, `role`, …
- Authentication: `Authorization: Bearer tsk_<64 hex>` from `POST /v1/auth/login`.
- Every response has `x-request-id` (yours if valid, otherwise a generated UUID). Quote it in bug reports.
- Times are RFC 3339 UTC; dates are `YYYY-MM-DD`.

## Endpoints

| Method | Path | Auth | Success | Notes |
|---|---|---|---|---|
| GET | `/health/live` | — | 200 `ok` | Process up |
| GET | `/health/ready` | — | 200 / 503 | DB reachable and not shutting down |
| GET | `/openapi.json` | — | 200 | This contract |
| POST | `/v1/auth/register` | — | 201 User | email ≤ 254, password 12–128 chars; 409 if the email exists (case-insensitive) |
| POST | `/v1/auth/login` | — | 200 `{token, expires_at}` | 401 for wrong password *and* unknown email |
| POST | `/v1/auth/logout` | Bearer | 204 | Revokes the presented token |
| GET | `/v1/me` | Bearer | 200 User | |
| GET | `/v1/tasks` | Bearer | 200 Page | `status`, `q`, `due_before`, `limit` (1–100, default 20), `cursor` |
| POST | `/v1/tasks` | Bearer | 201 Task | `title` (1–200), `description` (≤ 5000), `due_date` |
| GET | `/v1/tasks/{id}` | Bearer | 200 Task | 404 if missing **or not yours** |
| PATCH | `/v1/tasks/{id}` | Bearer | 200 Task | Any of `title`, `description`, `status`, `due_date` (`null` clears), `expected_version` |
| DELETE | `/v1/tasks/{id}` | Bearer | 204 | |
| GET | `/v1/admin/users` | Bearer, admin | 200 User[] | `limit` (1–200), `offset` (≤ 100 000) |

## Errors

```json
{"error": {"code": "validation_failed", "message": "validation failed",
           "fields": [{"field": "email", "message": "must be a valid email address"},
                      {"field": "password", "message": "must be 12-128 characters"}]}}
```

| Status | `code` | When |
|---|---|---|
| 400 | `invalid_body` | Malformed JSON or query, wrong types, unknown fields |
| 401 | `unauthorized` | Missing, invalid, expired or revoked token; failed login (`WWW-Authenticate: Bearer`) |
| 403 | `forbidden` | Authenticated but lacking the role |
| 404 | `not_found` | Unknown route or resource, or someone else's resource |
| 409 | `conflict` | Email taken; `expected_version` mismatch |
| 413 | `payload_too_large` | Body > 64 KiB |
| 422 | `validation_failed` | Semantic validation; **all** failing fields listed |
| 429 | `rate_limited` | With `Retry-After` (seconds) |
| 503 | `unavailable` | Pool exhausted, request timeout, shutting down |
| 500 | `internal` | Unexpected; details only in the server log (find them by request id) |

## Pagination

```bash
curl -s "localhost:8080/v1/tasks?limit=2" -H "authorization: Bearer $TOKEN"
# {"items":[…2 tasks…],"next_cursor":"1765590632716737.d923ed0b-…"}
curl -s "localhost:8080/v1/tasks?limit=2&cursor=1765590632716737.d923ed0b-…" -H "authorization: Bearer $TOKEN"
```

Newest first. `next_cursor` is absent on the last page. Treat the cursor as opaque, and keep the
same filters while paging.

## Search

`q` matches the title case-insensitively and **literally**: `%` and `_` are escaped, so
`q=50% off` does not match `500 offers` (tested).
