# Networking

## When Rust fits

Network services and clients where latency, memory per connection and correctness under failure
matter: proxies, gateways, brokers, protocol implementations, high-connection-count servers.
Async Rust (Tokio) handles tens of thousands of connections per process with small per-task
memory ([Async chapter](../09-async-programming/README.md)).

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Layer | Crate | Version | Status |
|---|---|---|---|
| Async runtime, TCP/UDP, timers | `tokio` | 1.54.2 | *used here* |
| HTTP/1 and HTTP/2 (low level) | `hyper` | 1.13.1 | through axum and reqwest |
| HTTP client | `reqwest` | 0.13.5 | *used here* |
| HTTP server | `axum` | 0.8.9 | *used here* |
| WebSockets | `tokio-tungstenite` | 0.29.0 | *used here* |
| TLS | `rustls` (aws-lc-rs provider) | via reqwest/sqlx | *used here* |
| gRPC | `tonic` | 0.14.10 | orientation |
| QUIC / HTTP/3 | `quinn` | 0.11.12 | orientation |
| DNS resolver | `hickory-resolver` | 0.26.4 | orientation |
| Socket options | `socket2` | 0.6.7 | orientation |
| Event loop without a runtime | `mio` | 1.2.6 | orientation |

## Projects in this repository

| Project | Shows |
|---|---|
| [`applications/tcp-kv`](../../applications/tcp-kv) | Length-prefixed binary framing, max frame size, idle timeouts, connection limits |
| [`applications/ws-chat`](../../applications/ws-chat) | WebSocket rooms on bounded broadcast channels (a slow reader lags and is told how many messages it missed; it never makes the room buffer more), ping-based disconnects, rate limiting |
| [`applications/reverse-proxy`](../../applications/reverse-proxy) | Load balancing, passive health checks, retries only where safe, timeouts → 504, streaming bodies |
| [`applications/downloader`](../../applications/downloader) | Concurrent downloads, resume with `Range`, size limits, safe file names |
| [`applications/notes-client`](../../applications/notes-client) | Typed API client: timeouts, `Retry-After`, retries only for idempotent methods, pagination |

## Engineering rules

1. **Framing.** TCP is a byte stream, not messages. Every protocol needs framing (length prefix,
   delimiter) and a **maximum frame size** checked *before* allocating (tcp-kv).
2. **Timeouts everywhere:** connect, read, idle, whole request. A peer that stops reading must not
   hold a task forever.
3. **Bounded per-connection state** and a connection limit. Slow consumers lose messages or get
   disconnected by an explicit policy; unbounded buffering per client is a memory leak under load
   (ws-chat: lagging readers skip messages and receive a notice).
4. **Retries only for idempotent operations,** with budget, backoff and jitter. A connect failure is
   safe to retry (nothing was sent); a timeout after sending a POST is not (reverse-proxy).
5. **Cancellation safety** in `select!` loops ([async patterns](../09-async-programming/patterns.md)).
6. **Graceful shutdown:** stop accepting, drain, deadline.

## Pitfalls

- Blocking calls (`std::net`, file I/O, heavy CPU) inside async tasks stall the runtime worker.
- `read_to_end` / unbounded `BytesMut` growth on untrusted peers.
- Forgetting `TCP_NODELAY` for small request/response protocols (Nagle + delayed ACK adds latency).
- Trusting `X-Forwarded-For` from anyone ([Security](../19-security/README.md)).
