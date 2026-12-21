# ws-chat (intermediate): WebSocket chat server

```bash
cargo run -q -p ws-chat                                     # 127.0.0.1:3000
websocat 'ws://127.0.0.1:3000/ws/general?name=alice'        # any WebSocket client works
```

Protocol: send plain text; receive JSON events `message`, `join`, `leave`, `lagged`, `rejected`.

| Concern | Implementation |
|---|---|
| Fan-out | One bounded `broadcast` channel per room; messages shared as `Arc<str>` (serialized once) |
| Slow clients | They lag and get `{"type":"lagged","missed":N}`; the room never waits for them |
| Memory | Room capacity × message size; empty rooms are removed |
| Abuse | Name/room validation, `max_message_size`/`max_frame_size` (oversized → connection closed), text length, token-bucket rate limit per connection, connection cap checked *before* upgrade (HTTP 503) |
| Dead peers | Server pings every `heartbeat`; silent for 2× → disconnect |
| Shutdown | WebSockets would hold axum's graceful shutdown open forever, so a `CancellationToken` makes every connection send Close 1001 and end |

Not covered: authentication (names are self-asserted), history/persistence, horizontal scaling
(rooms live in one process; multiple instances need a shared bus such as Redis pub/sub or NATS),
TLS (terminate at a reverse proxy).
