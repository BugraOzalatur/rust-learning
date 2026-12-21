# notifier (advanced): event-driven webhook notifications

Publishers send events; subscribers receive matching ones as signed HTTP webhooks.

```bash
export BILLING_HOOK_SECRET="$(openssl rand -hex 32)"     # secrets come from the environment
echo '[{"name":"billing","url":"http://127.0.0.1:9000/hook","patterns":["orders.#"],"secret_env":"BILLING_HOOK_SECRET"}]' > subs.json
cargo run -q -p notifier -- --config subs.json
curl -s -XPOST localhost:8090/events -H 'content-type: application/json' \
  -d '{"id":"evt-1","topic":"orders.created","payload":{"order":42}}'      # → 202 {"queued":1,...}
curl -s localhost:8090/stats; curl -s localhost:8090/dead-letters
```

## Architecture

```text
POST /events ─▶ validate ─▶ dedup (last N ids) ─▶ topic match ─▶ try_send per subscriber
                                                                  │ full → dead letter "queue full"
              per subscriber: [bounded queue] ─▶ worker ─▶ POST (signed) ─▶ 2xx delivered
                                                          ├─ 5xx/408/429/timeout/connect → backoff + full jitter → retry
                                                          └─ other 4xx / attempts exhausted → dead letter
```

| Decision | Why |
|---|---|
| One queue + worker per subscriber | A slow or dead endpoint can't delay others (tested: the fast subscriber gets all 5 events while the slow one is stuck) |
| `try_send`, never block the publisher | Publish latency stays independent of subscribers; overflow is **dead-lettered**, not silently dropped |
| Sequential delivery per subscriber | FIFO order per subscriber; the cost is head-of-line blocking during retries |
| Topic patterns `*` / `#` (AMQP rules) | Familiar, cheap to match: O(segments) |
| HMAC-SHA256 over `"{timestamp}.{body}"` via `aws-lc-rs` | Receivers authenticate the sender; the signed timestamp lets them reject replays. No hand-rolled crypto; RFC 4231 test vector checked. aws-lc-rs is the crypto library rustls already compiles for reqwest, so no second crypto stack is added |
| Secrets in `Redacted<Vec<u8>>`, loaded from env vars named in config | Never in config files, logs or `Debug` output |
| Redirects not followed; `HTTP_PROXY` ignored | A redirecting webhook is a misconfiguration; following it could leak signed payloads |

## Delivery semantics

- **At-least-once per subscriber, while the process lives.** If a receiver processes a request but the response is lost (timeout), the event is sent again. Receivers must deduplicate on `x-event-id`.
- **Publisher-side dedup:** the same `id` within the last `dedup_window` (10 000) ids is accepted but not re-queued (`"duplicate": true`). A count-based window: ids older than that can be delivered again.
- **Not durable:** queues and dead letters live in memory. A crash loses queued events. Durability needs an outbox table (write the event in the same transaction as the business change) or a log such as Kafka or NATS JetStream; see Production B for persistence patterns.
- **Shutdown:** stop accepting (503) → drain for the grace period → cancel; every undelivered event becomes a dead letter with its reason (tested: 3 × "shutdown before delivery" + 1 × "shutdown during delivery").

## Resources and complexity

Memory ≤ subscribers × `queue_capacity` events (shared via `Arc`: one copy per event, not per subscriber)
+ `dedup_window` ids + `dead_letter_capacity` dead letters (oldest evicted, counted in `dead_letters_evicted`).
Publish: O(subscribers × patterns). One Tokio task per subscriber.

## Failure modes

| Failure | Behaviour |
|---|---|
| Receiver returns 503 / 429 / 408, times out or refuses connections | Retried up to `max_attempts` (6) with exponential backoff (0.5 s → 60 s cap) and full jitter |
| Receiver returns 400 / 401 / 404 … | Dead-lettered after 1 attempt (retrying won't help) |
| Receiver hangs | `request_timeout` (10 s) per attempt |
| Subscriber queue full | Dead letter "queue full"; `dropped` in the publish response |
| Invalid topic or id; malformed JSON; body > 256 KiB | 400 / 4xx; nothing queued |
| Dead-letter store full | Oldest evicted and counted |

## Testing

7 end-to-end tests against in-process receivers that verify every signature:
- topic routing and FIFO order;
- transient vs permanent failures with exact hit counts (503, 429, then 200 = 3 hits; 400 = 1 hit);
- giving up after `max_attempts`;
- slow-subscriber isolation with overflow dead-lettered and order kept after release;
- deduplication and validation;
- shutdown accounting;
- the HTTP API.

Unit tests cover topic matching and validation, signature tampering (key, timestamp, body,
format), the RFC 4231 HMAC vector, dedup eviction and backoff bounds and jitter. Stable across
5 consecutive runs.
