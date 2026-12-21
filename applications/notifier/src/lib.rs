//! Event-driven webhook notifications.
//!
//! ```text
//! publish(event) ─▶ validate ─▶ dedup window ─▶ for each subscriber whose pattern matches:
//!                                                  try_send ─▶ [bounded queue] ─▶ worker ─▶ POST webhook (signed)
//!                                                     │ full                          │ retry w/ backoff+jitter
//!                                                     └────────▶ dead letters ◀───────┘ permanent error / attempts exhausted / shutdown
//! ```
//!
//! **Delivery semantics:** at-least-once per subscriber while the process runs. A timeout after
//! the receiver processed the request causes a retry, so receivers must deduplicate by
//! `x-event-id`. Order is FIFO per subscriber; retries block that subscriber's queue
//! (head-of-line) but never other subscribers. Nothing is persisted: a crash loses queued events
//! (see `LIMITATIONS` in the README).
//!
//! **Signatures:** `x-signature: sha256=<hex HMAC-SHA256(secret, "{timestamp}.{body}")>` and
//! `x-timestamp`. Receivers verify with [`verify_signature`] (constant time) and reject stale
//! timestamps to limit replay.

pub mod topic;

use aws_lc_rs::hmac;
use error_handling::Redacted;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// An event to deliver.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Event {
    /// Unique id chosen by the publisher; also the idempotency key.
    pub id: String,
    /// Topic, e.g. `orders.created`.
    pub topic: String,
    /// Arbitrary JSON.
    pub payload: serde_json::Value,
}

/// A webhook subscriber.
#[derive(Debug, Clone)]
pub struct Subscriber {
    /// Name (for stats).
    pub name: String,
    /// Endpoint.
    pub url: reqwest::Url,
    /// Topic patterns.
    pub patterns: Vec<String>,
    /// Signing secret (never printed).
    pub secret: Redacted<Vec<u8>>,
}

/// Tuning.
#[derive(Debug, Clone)]
pub struct Config {
    /// Per-subscriber queue length.
    pub queue_capacity: usize,
    /// Delivery attempts before dead-lettering.
    pub max_attempts: u32,
    /// First retry delay (doubles each attempt, full jitter).
    pub base_backoff: Duration,
    /// Retry delay cap.
    pub max_backoff: Duration,
    /// Per-request timeout.
    pub request_timeout: Duration,
    /// How many recent event ids are remembered for deduplication.
    pub dedup_window: usize,
    /// Dead letters kept (oldest dropped first).
    pub dead_letter_capacity: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            queue_capacity: 1000,
            max_attempts: 6,
            base_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(60),
            request_timeout: Duration::from_secs(10),
            dedup_window: 10_000,
            dead_letter_capacity: 1000,
        }
    }
}

/// An event that could not be delivered to one subscriber.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DeadLetter {
    /// Subscriber name.
    pub subscriber: String,
    /// The event.
    pub event: Event,
    /// Why.
    pub reason: String,
    /// Attempts made.
    pub attempts: u32,
}

/// Per-subscriber counters.
#[derive(Debug, Default, Serialize)]
pub struct SubscriberStats {
    /// Events accepted into the queue.
    pub queued: AtomicU64,
    /// Events delivered (2xx).
    pub delivered: AtomicU64,
    /// HTTP attempts, including retries.
    pub attempts: AtomicU64,
    /// Events dead-lettered.
    pub dead: AtomicU64,
}

/// Result of [`Notifier::publish`].
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
pub struct Published {
    /// Subscribers the event was queued for.
    pub queued: usize,
    /// Subscribers whose queue was full (dead-lettered immediately).
    pub dropped: usize,
    /// The id was seen recently; nothing was queued.
    pub duplicate: bool,
}

/// Publish errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PublishError {
    /// Bad topic.
    #[error("invalid topic (lowercase dot-separated segments of [a-z0-9_-], at most 128 bytes)")]
    Topic,
    /// Bad id.
    #[error("event id must be 1-128 visible ASCII characters")]
    Id,
    /// `shutdown` started.
    #[error("shutting down")]
    ShuttingDown,
}

/// Configuration errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// A pattern is malformed.
    #[error("subscriber `{0}` has an invalid topic pattern")]
    Pattern(String),
    /// Zero capacity or attempts.
    #[error("capacities and max_attempts must be greater than zero")]
    Zero,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Bounded "seen recently" set: FIFO eviction.
#[derive(Debug)]
struct Dedup {
    set: HashSet<String>,
    order: VecDeque<String>,
    cap: usize,
}

impl Dedup {
    /// True if newly inserted.
    fn insert(&mut self, id: &str) -> bool {
        if self.set.contains(id) {
            return false;
        }
        if self.order.len() == self.cap
            && let Some(old) = self.order.pop_front()
        {
            self.set.remove(&old);
        }
        self.set.insert(id.to_owned());
        self.order.push_back(id.to_owned());
        true
    }
}

#[derive(Debug)]
struct DeadLetters {
    items: VecDeque<DeadLetter>,
    cap: usize,
    evicted: u64,
}

struct Shared {
    cfg: Config,
    client: reqwest::Client,
    dead: Mutex<DeadLetters>,
    cancel: CancellationToken,
}

impl Shared {
    fn dead_letter(&self, stats: &SubscriberStats, d: DeadLetter) {
        stats.dead.fetch_add(1, Ordering::Relaxed);
        let mut dl = lock(&self.dead);
        if dl.items.len() == dl.cap {
            dl.items.pop_front();
            dl.evicted += 1;
        }
        dl.items.push_back(d);
    }
}

struct Sub {
    name: String,
    patterns: Vec<String>,
    tx: mpsc::Sender<Arc<Event>>,
    stats: Arc<SubscriberStats>,
}

/// The service.
pub struct Notifier {
    shared: Arc<Shared>,
    subs: Mutex<Option<Vec<Sub>>>, // None after shutdown starts
    dedup: Mutex<Dedup>,
    workers: Mutex<JoinSet<()>>,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notifier")
            .field("cfg", &self.shared.cfg)
            .finish_non_exhaustive()
    }
}

/// Snapshot for monitoring.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StatsSnapshot {
    /// `(name, queued, delivered, attempts, dead)` per subscriber.
    pub subscribers: Vec<(String, u64, u64, u64, u64)>,
    /// Dead letters currently held.
    pub dead_letters: usize,
    /// Dead letters evicted because the store was full.
    pub dead_letters_evicted: u64,
}

/// Signs `"{timestamp}.{body}"`; returns `sha256=<hex>`.
#[must_use]
pub fn sign(secret: &[u8], timestamp: u64, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(timestamp.to_string().as_bytes());
    ctx.update(b".");
    ctx.update(body);
    let tag = ctx.sign();
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256={hex}")
}

// ANCHOR: verify_signature
/// Verifies an `x-signature` header in constant time (for receivers and tests).
/// Also check that `timestamp` is recent; this function does not know the time.
#[must_use]
pub fn verify_signature(secret: &[u8], timestamp: u64, body: &[u8], header: &str) -> bool {
    let Some(hex) = header.strip_prefix("sha256=") else {
        return false;
    };
    if hex.len() != 64 || !hex.is_ascii() {
        return false;
    }
    let Ok(tag) = (0..32)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
    else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let mut msg = timestamp.to_string().into_bytes();
    msg.push(b'.');
    msg.extend_from_slice(body);
    hmac::verify(&key, &msg, &tag).is_ok()
}
// ANCHOR_END: verify_signature

enum Outcome {
    Delivered,
    Retry(String),
    Permanent(String),
}

/// Exponential backoff with full jitter: uniform in `[0, min(max, base·2^(attempt-1))]`.
fn backoff(cfg: &Config, attempt: u32, rng: &mut u64) -> Duration {
    let exp = cfg
        .base_backoff
        .saturating_mul(1 << attempt.saturating_sub(1).min(20))
        .min(cfg.max_backoff);
    // xorshift64: fine for jitter, not for anything security-related.
    *rng ^= *rng << 13;
    *rng ^= *rng >> 7;
    *rng ^= *rng << 17;
    let nanos = u64::try_from(exp.as_nanos()).unwrap_or(u64::MAX);
    Duration::from_nanos(if nanos == 0 { 0 } else { *rng % (nanos + 1) })
}

async fn deliver_once(
    shared: &Shared,
    url: &reqwest::Url,
    secret: &[u8],
    event: &Event,
    body: &[u8],
) -> Outcome {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let req = shared
        .client
        .post(url.clone())
        .header("content-type", "application/json")
        .header("x-event-id", &event.id)
        .header("x-event-topic", &event.topic)
        .header("x-timestamp", ts.to_string())
        .header("x-signature", sign(secret, ts, body))
        .body(body.to_vec());
    match req.send().await {
        Ok(r) if r.status().is_success() => Outcome::Delivered,
        Ok(r) => {
            let s = r.status();
            // 408 and 429 are "try again later"; other 4xx won't change on retry.
            if s.is_client_error() && s.as_u16() != 408 && s.as_u16() != 429 {
                Outcome::Permanent(format!("HTTP {}", s.as_u16()))
            } else {
                Outcome::Retry(format!("HTTP {}", s.as_u16()))
            }
        }
        Err(e) if e.is_timeout() => Outcome::Retry("timeout".to_owned()),
        Err(e) if e.is_connect() => Outcome::Retry("connection failed".to_owned()),
        Err(_) => Outcome::Retry("transport error".to_owned()),
    }
}

async fn worker(
    shared: Arc<Shared>,
    sub: Subscriber,
    mut rx: mpsc::Receiver<Arc<Event>>,
    stats: Arc<SubscriberStats>,
    seed: u64,
) {
    let mut rng = seed | 1;
    let dead = |event: &Event, reason: String, attempts: u32| {
        shared.dead_letter(
            &stats,
            DeadLetter {
                subscriber: sub.name.clone(),
                event: event.clone(),
                reason,
                attempts,
            },
        );
    };
    while let Some(event) = rx.recv().await {
        if shared.cancel.is_cancelled() {
            dead(&event, "shutdown before delivery".to_owned(), 0);
            continue; // keep draining so every queued event is accounted for
        }
        let body = serde_json::to_vec(&*event).expect("Event always serializes");
        let mut attempt = 0;
        loop {
            attempt += 1;
            stats.attempts.fetch_add(1, Ordering::Relaxed);
            let outcome = tokio::select! {
                o = deliver_once(&shared, &sub.url, sub.secret.expose(), &event, &body) => o,
                () = shared.cancel.cancelled() => Outcome::Permanent("shutdown during delivery".to_owned()),
            };
            match outcome {
                Outcome::Delivered => {
                    stats.delivered.fetch_add(1, Ordering::Relaxed);
                    break;
                }
                Outcome::Permanent(reason) => {
                    dead(&event, reason, attempt);
                    break;
                }
                Outcome::Retry(reason) if attempt >= shared.cfg.max_attempts => {
                    dead(
                        &event,
                        format!("gave up after {attempt} attempts: {reason}"),
                        attempt,
                    );
                    break;
                }
                Outcome::Retry(_) => {
                    let wait = backoff(&shared.cfg, attempt, &mut rng);
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = shared.cancel.cancelled() => {
                            dead(&event, "shutdown while waiting to retry".to_owned(), attempt);
                            break;
                        }
                    }
                }
            }
        }
    }
}

impl Notifier {
    /// Starts one worker per subscriber. Must be called inside a Tokio runtime.
    ///
    /// # Errors
    /// Invalid patterns or zero-sized limits; HTTP client construction.
    pub fn start(cfg: Config, subscribers: Vec<Subscriber>) -> anyhow::Result<Arc<Self>> {
        if cfg.queue_capacity == 0
            || cfg.max_attempts == 0
            || cfg.dedup_window == 0
            || cfg.dead_letter_capacity == 0
        {
            return Err(ConfigError::Zero.into());
        }
        for s in &subscribers {
            if s.patterns.is_empty() || !s.patterns.iter().all(|p| topic::valid_pattern(p)) {
                return Err(ConfigError::Pattern(s.name.clone()).into());
            }
        }
        let client = reqwest::Client::builder()
            .timeout(cfg.request_timeout)
            .connect_timeout(cfg.request_timeout.min(Duration::from_secs(5)))
            .redirect(reqwest::redirect::Policy::none()) // a webhook redirect is a misconfiguration, not a hint
            .no_proxy()
            .user_agent("notifier-webhooks")
            .build()?;
        let shared = Arc::new(Shared {
            dead: Mutex::new(DeadLetters {
                items: VecDeque::new(),
                cap: cfg.dead_letter_capacity,
                evicted: 0,
            }),
            client,
            cancel: CancellationToken::new(),
            cfg,
        });
        let mut workers = JoinSet::new();
        let mut subs = Vec::new();
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| u64::from(d.subsec_nanos()));
        for (i, s) in (0u64..).zip(subscribers) {
            let (tx, rx) = mpsc::channel(shared.cfg.queue_capacity);
            let stats = Arc::new(SubscriberStats::default());
            subs.push(Sub {
                name: s.name.clone(),
                patterns: s.patterns.clone(),
                tx,
                stats: Arc::clone(&stats),
            });
            workers.spawn(worker(
                Arc::clone(&shared),
                s,
                rx,
                stats,
                seed.wrapping_add(i.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            ));
        }
        let dedup = Dedup {
            set: HashSet::new(),
            order: VecDeque::new(),
            cap: shared.cfg.dedup_window,
        };
        Ok(Arc::new(Self {
            shared,
            subs: Mutex::new(Some(subs)),
            dedup: Mutex::new(dedup),
            workers: Mutex::new(workers),
        }))
    }

    /// Validates, deduplicates and fans out an event. Never blocks: a full subscriber queue
    /// dead-letters the event for that subscriber instead of slowing the publisher.
    ///
    /// # Errors
    /// [`PublishError`].
    pub fn publish(&self, event: Event) -> Result<Published, PublishError> {
        if !topic::valid_topic(&event.topic) {
            return Err(PublishError::Topic);
        }
        if event.id.is_empty()
            || event.id.len() > 128
            || !event.id.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(PublishError::Id);
        }
        let subs = lock(&self.subs);
        let Some(subs) = subs.as_ref() else {
            return Err(PublishError::ShuttingDown);
        };
        if !lock(&self.dedup).insert(&event.id) {
            return Ok(Published {
                duplicate: true,
                ..Published::default()
            });
        }
        let event = Arc::new(event);
        let mut out = Published::default();
        for s in subs
            .iter()
            .filter(|s| s.patterns.iter().any(|p| topic::matches(p, &event.topic)))
        {
            match s.tx.try_send(Arc::clone(&event)) {
                Ok(()) => {
                    s.stats.queued.fetch_add(1, Ordering::Relaxed);
                    out.queued += 1;
                }
                Err(_) => {
                    out.dropped += 1;
                    let d = DeadLetter {
                        subscriber: s.name.clone(),
                        event: (*event).clone(),
                        reason: "queue full".to_owned(),
                        attempts: 0,
                    };
                    self.shared.dead_letter(&s.stats, d);
                }
            }
        }
        Ok(out)
    }

    /// Monitoring snapshot.
    #[must_use]
    pub fn stats(&self) -> StatsSnapshot {
        let subs = lock(&self.subs);
        let rows = subs
            .iter()
            .flatten()
            .map(|s| {
                let st = &s.stats;
                let g = |c: &AtomicU64| c.load(Ordering::Relaxed);
                (
                    s.name.clone(),
                    g(&st.queued),
                    g(&st.delivered),
                    g(&st.attempts),
                    g(&st.dead),
                )
            })
            .collect();
        let dl = lock(&self.shared.dead);
        StatsSnapshot {
            subscribers: rows,
            dead_letters: dl.items.len(),
            dead_letters_evicted: dl.evicted,
        }
    }

    /// Current dead letters, oldest first.
    #[must_use]
    pub fn dead_letters(&self) -> Vec<DeadLetter> {
        lock(&self.shared.dead).items.iter().cloned().collect()
    }

    /// Stops accepting events, lets workers drain for up to `grace`, then cancels: in-flight
    /// retries and still-queued events become dead letters. Returns true if everything drained.
    pub async fn shutdown(&self, grace: Duration) -> bool {
        drop(lock(&self.subs).take()); // drops the senders: workers end once their queue is empty
        let mut workers = std::mem::take(&mut *lock(&self.workers));
        let drained = tokio::time::timeout(grace, async {
            while workers.join_next().await.is_some() {}
        })
        .await
        .is_ok();
        if !drained {
            self.shared.cancel.cancel();
            while workers.join_next().await.is_some() {} // workers dead-letter what's left and exit
        }
        drained
    }
}

/// HTTP API: `POST /events`, `GET /stats`, `GET /dead-letters`.
pub fn router(n: Arc<Notifier>) -> axum::Router {
    use axum::extract::State;
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    use axum::{Json, response::IntoResponse};
    async fn publish(
        State(n): State<Arc<Notifier>>,
        Json(e): Json<Event>,
    ) -> axum::response::Response {
        match n.publish(e) {
            Ok(p) => (StatusCode::ACCEPTED, Json(p)).into_response(),
            Err(PublishError::ShuttingDown) => {
                (StatusCode::SERVICE_UNAVAILABLE, "shutting down").into_response()
            }
            Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        }
    }
    axum::Router::new()
        .route("/events", post(publish))
        .route(
            "/stats",
            get(|State(n): State<Arc<Notifier>>| async move { Json(n.stats()) }),
        )
        .route(
            "/dead-letters",
            get(|State(n): State<Arc<Notifier>>| async move { Json(n.dead_letters()) }),
        )
        .layer(axum::extract::DefaultBodyLimit::max(256 * 1024))
        .with_state(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_round_trip_and_reject_tampering() {
        let sig = sign(b"secret", 1_700_000_000, b"{\"a\":1}");
        assert!(sig.starts_with("sha256=") && sig.len() == 7 + 64);
        assert!(verify_signature(
            b"secret",
            1_700_000_000,
            b"{\"a\":1}",
            &sig
        ));
        assert!(
            !verify_signature(b"other", 1_700_000_000, b"{\"a\":1}", &sig),
            "wrong key"
        );
        assert!(
            !verify_signature(b"secret", 1_700_000_001, b"{\"a\":1}", &sig),
            "timestamp is signed"
        );
        assert!(
            !verify_signature(b"secret", 1_700_000_000, b"{\"a\":2}", &sig),
            "body is signed"
        );
        assert!(!verify_signature(
            b"secret",
            1_700_000_000,
            b"{\"a\":1}",
            "sha256=zz"
        ));
        assert!(!verify_signature(
            b"secret",
            1_700_000_000,
            b"{\"a\":1}",
            &sig.replace("sha256=", "sha1=")
        ));
    }

    #[test]
    fn hmac_matches_rfc_4231_test_case_2() {
        // RFC 4231 §4.3: key "Jefe", data "what do ya want for nothing?".
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"Jefe");
        let tag = hmac::sign(&key, b"what do ya want for nothing?");
        let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn dedup_window_evicts_oldest() {
        let mut d = Dedup {
            set: HashSet::new(),
            order: VecDeque::new(),
            cap: 2,
        };
        assert!(d.insert("a") && d.insert("b"));
        assert!(!d.insert("a"));
        assert!(d.insert("c")); // evicts "a"
        assert!(d.insert("a"), "outside the window again");
    }

    #[test]
    fn backoff_is_bounded_and_jittered() {
        let cfg = Config {
            base_backoff: Duration::from_millis(100),
            max_backoff: Duration::from_secs(1),
            ..Config::default()
        };
        let mut rng = 12345;
        for attempt in 1..30 {
            let cap = Duration::from_millis(100)
                .saturating_mul(1 << (attempt - 1).min(20))
                .min(Duration::from_secs(1));
            assert!(backoff(&cfg, attempt, &mut rng) <= cap);
        }
        let samples: HashSet<_> = (0..20).map(|_| backoff(&cfg, 5, &mut rng)).collect();
        assert!(samples.len() > 10, "jitter spreads retries");
    }
}
