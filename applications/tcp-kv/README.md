# tcp-kv (intermediate): TCP client and server

```bash
cargo run -q -p tcp-kv --bin kv-server &          # listens on 127.0.0.1:7878
cargo run -q -p tcp-kv --bin kv -- set greeting hello
cargo run -q -p tcp-kv --bin kv -- get greeting   # hello
kill %1                                           # graceful shutdown
```

| Concern | Implementation |
|---|---|
| Message boundaries on a byte stream | 4-byte length prefix (`protocol.rs`) |
| Hostile lengths | `MAX_FRAME` = 64 KiB checked *before* allocating |
| Validation | Every length field checked on decode; malformed → error response, connection kept |
| Connection limit | `Semaphore::try_acquire_owned`; over the limit → "server busy" and close (no unbounded queue) |
| Memory limit | `max_keys` |
| Slow/idle clients | `idle_timeout` around each frame read |
| Shared state | `Arc<Mutex<HashMap>>` (std mutex, never held across `.await`; poisoning recovered) |
| Graceful shutdown | `CancellationToken`; stop accepting, finish in-flight requests, grace deadline, then abort |
| Client | Timeout on connect and on every call; `TCP_NODELAY` |

Not covered: TLS (use `tokio-rustls`), authentication, persistence, pipelining (one
request in flight per connection), and the idle timeout does not limit a slow sender that
trickles one byte at a time inside a frame. That needs a per-frame deadline, an exercise.
