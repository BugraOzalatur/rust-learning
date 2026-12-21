# reverse-proxy (advanced): HTTP reverse proxy

```bash
cargo run -q --release -p reverse-proxy --bin rproxy -- \
  --listen 127.0.0.1:8080 --upstream http://127.0.0.1:3000 --upstream http://127.0.0.1:3001
curl -s localhost:8080/_proxy/health      # upstream health as JSON (not proxied)
```

## Request path

```text
client ─▶ permit (503 if none) ─▶ buffer body ≤ max_body (413) ─▶ rewrite headers
       ─▶ pick upstream (round robin, skip ejected) ─▶ send, timeout on response headers
       ─▶ connect error? next upstream (≤ 3 tries) │ timeout → 504 │ other error → 502
       ─▶ stream the response back (permit held until the body ends)
```

| Concern | Behaviour |
|---|---|
| Hop-by-hop headers | `Connection`, `Keep-Alive`, `TE`, `Trailer`, `Transfer-Encoding`, `Upgrade`, `Proxy-Authenticate`, `Proxy-Authorization` **and every header named in `Connection`** are removed both ways (RFC 9110 §7.6.1) |
| Forwarding headers | `X-Forwarded-For` appended (`client, 127.0.0.1`), `X-Forwarded-Proto: http`, `X-Forwarded-Host` = original `Host`; `Host` becomes the upstream's |
| Request ID | A valid incoming `x-request-id` (≤ 64 chars of `[A-Za-z0-9._-]`) is kept, otherwise one is generated; sent upstream and returned to the client, error responses included |
| Retries | **Only on connect errors**, for any method: a refused connection means no byte reached the upstream, so nothing can run twice. Timeouts and resets are never retried (the request may have run; retrying would also pile load onto a slow backend). Tested: 6 POSTs with one dead upstream run exactly 6 times |
| Passive health | `eject_after` consecutive transport failures → ejected for `eject_for`; afterwards one failure re-ejects it (half-open) and one success resets it. All ejected → try all anyway (panic mode) |
| Timeouts | connect (2 s), response headers (30 s), idle gap between body chunks (30 s) |
| Limits | `max_body` (1 MiB; enforced for chunked bodies too), `max_concurrency` (1024; checked **before** reading the body) |
| Redirects / env proxies | Passed through untouched / `HTTP_PROXY` ignored for backend traffic |
| Shutdown | Ctrl-C stops accepting; in-flight requests get `--grace-secs`, then are dropped |

**Complexity:** O(upstreams) to pick (linear scan, fine for tens of backends). **Memory:** up to
`max_concurrency × max_body` for buffered request bodies (1 GiB with the defaults, which is the price of retryable bodies;
lower one of them for small hosts). Response bodies are streamed: O(chunk) per request.

## Measurements

`cargo run --release -p reverse-proxy --example overhead`: Apple M5, rustc 1.100.1. Load generator,
proxy and upstream share one machine and one Tokio runtime. 32 concurrent keep-alive clients ×
500 GETs, 19-byte response. Three runs:

| Run | direct req/s | direct p50 / p99 | proxied req/s | proxied p50 / p99 |
|---|---|---|---|---|
| 1 | 131 073 | 235 µs / 439 µs | 66 667 | 468 µs / 738 µs |
| 2 | 101 712 | 282 µs / 928 µs | 36 269 | 697 µs / 3.56 ms |
| 3 | 139 045 | 223 µs / 387 µs | 60 422 | 491 µs / 1.40 ms |

The proxy roughly halves localhost throughput and doubles median latency. Expected: every request
becomes two HTTP exchanges, and here all three parties compete for the same 10 cores, so the load
generator itself is a bottleneck. Run-to-run variance is large (run 2). Measure on separate machines
before drawing conclusions. Over a real network, the added ~0.25 ms is small next to network RTT.

## Failure modes and limits

- Not supported: WebSocket/`Upgrade` (stripped as hop-by-hop), HTTP/2 to clients, TLS termination, streaming *request* bodies (buffered so they can be retried), active health checks, response trailers.
- reqwest adds `Accept: */*` when the client sent no `Accept` (verified in reqwest 0.13.5 source).
- Upstream 5xx responses are passed through and don't count as health failures (only transport errors do).
- `X-Forwarded-For` from clients is trusted and appended to; behind another proxy, strip it at the edge.
- `max_concurrency × max_body` bounds memory; there's no per-client rate limiting (see `ws-chat`'s token bucket).

## Testing

8 end-to-end tests on real sockets with in-process axum upstreams:
- header rewriting in both directions;
- request IDs and status passthrough;
- exact round-robin spread (10/10/10);
- safe retry plus ejection (the dead upstream gets exactly 2 attempts);
- 502 when all upstreams are down;
- 504 with no retry (slow upstream hit once, fast one never);
- 413 for sized and chunked bodies;
- streaming plus the concurrency limit: the first chunk arrives while the upstream is still mid-body, a second request gets 503 while the stream holds the only permit, and the permit is released after the stream ends.

Plus unit tests for header stripping and request-ID validation. Stable across 5 consecutive runs.
