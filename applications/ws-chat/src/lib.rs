//! WebSocket chat: `GET /ws/{room}?name=alice`.
//!
//! Each room is a bounded `tokio::sync::broadcast` channel. A client that reads too slowly
//! falls behind and receives a `lagged` notice with the number of missed messages: one slow
//! client never blocks the room, and memory per room is bounded by the channel capacity.

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Concurrent WebSocket connections.
    pub max_connections: usize,
    /// Buffered messages per room before slow readers lag.
    pub room_capacity: usize,
    /// Largest accepted WebSocket message, in bytes.
    pub max_message_bytes: usize,
    /// Characters per chat message.
    pub max_text_chars: usize,
    /// Token bucket: burst size.
    pub rate_burst: u32,
    /// Token bucket: tokens per second.
    pub rate_per_sec: u32,
    /// Server ping interval; a client silent for 2× this is disconnected.
    pub heartbeat: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_connections: 1000,
            room_capacity: 64,
            max_message_bytes: 4096,
            max_text_chars: 1000,
            rate_burst: 10,
            rate_per_sec: 5,
            heartbeat: Duration::from_secs(30),
        }
    }
}

/// Events sent to clients, as JSON text frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A chat message.
    Message {
        /// Sender.
        from: String,
        /// Text.
        text: String,
    },
    /// Someone joined.
    Join {
        /// Name.
        name: String,
    },
    /// Someone left.
    Leave {
        /// Name.
        name: String,
    },
    /// This client missed messages because it read too slowly.
    Lagged {
        /// Number skipped.
        missed: u64,
    },
    /// A message from this client was rejected.
    Rejected {
        /// Why.
        reason: String,
    },
}

/// Token bucket rate limiter.
#[derive(Debug, Clone)]
pub struct TokenBucket {
    tokens: f64,
    burst: f64,
    per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    /// Full bucket.
    #[must_use]
    pub fn new(burst: u32, per_sec: u32, now: Instant) -> Self {
        Self {
            tokens: f64::from(burst),
            burst: f64::from(burst),
            per_sec: f64::from(per_sec),
            last: now,
        }
    }

    /// Takes one token if available.
    pub fn try_take(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.per_sec).min(self.burst);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Shared server state.
#[derive(Debug, Clone)]
pub struct AppState {
    rooms: Arc<Mutex<HashMap<String, broadcast::Sender<Arc<str>>>>>,
    permits: Arc<Semaphore>,
    limits: Limits,
    shutdown: CancellationToken,
}

impl AppState {
    /// New state; cancel `shutdown` to close every connection.
    #[must_use]
    pub fn new(limits: Limits, shutdown: CancellationToken) -> Self {
        Self {
            rooms: Arc::default(),
            permits: Arc::new(Semaphore::new(limits.max_connections)),
            limits,
            shutdown,
        }
    }

    fn join(&self, room: &str) -> (broadcast::Sender<Arc<str>>, broadcast::Receiver<Arc<str>>) {
        let mut rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        let tx = rooms
            .entry(room.to_owned())
            .or_insert_with(|| broadcast::channel(self.limits.room_capacity).0)
            .clone();
        let rx = tx.subscribe();
        (tx, rx)
    }

    fn leave(&self, room: &str) {
        let mut rooms = self.rooms.lock().unwrap_or_else(PoisonError::into_inner);
        if rooms.get(room).is_some_and(|tx| tx.receiver_count() == 0) {
            rooms.remove(room); // last member gone: free the room
        }
    }

    /// Number of rooms with at least one member.
    #[must_use]
    pub fn room_count(&self) -> usize {
        self.rooms
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

fn valid_ident(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn encode(e: &Event) -> Arc<str> {
    // Serializing these plain enums cannot fail; fall back to an empty object rather than panic.
    serde_json::to_string(e)
        .unwrap_or_else(|_| "{}".to_owned())
        .into()
}

/// The router.
pub fn app(state: AppState) -> Router {
    Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({"status": "ok"})) }),
        )
        .route("/ws/{room}", get(ws_handler))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
struct Params {
    name: String,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Path(room): Path<String>,
    Query(p): Query<Params>,
    State(state): State<AppState>,
) -> Response {
    if !valid_ident(&room) || !valid_ident(&p.name) {
        return (
            StatusCode::BAD_REQUEST,
            "room and name must be 1-32 chars of [A-Za-z0-9_-]",
        )
            .into_response();
    }
    // Check capacity *before* upgrading, so overload is a cheap HTTP 503.
    let Ok(permit) = Arc::clone(&state.permits).try_acquire_owned() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "too many connections").into_response();
    };
    let max = state.limits.max_message_bytes;
    ws.max_message_size(max)
        .max_frame_size(max)
        .on_upgrade(move |socket| client(socket, room, p.name, state, permit))
}

async fn client(
    socket: WebSocket,
    room: String,
    name: String,
    state: AppState,
    _permit: OwnedSemaphorePermit,
) {
    let (tx, mut rx) = state.join(&room);
    let (mut sink, mut stream) = socket.split();
    let _ = tx.send(encode(&Event::Join { name: name.clone() })); // Err = no receivers, impossible: we hold one
    let lim = state.limits;
    let mut bucket = TokenBucket::new(lim.rate_burst, lim.rate_per_sec, Instant::now());
    let mut ping = tokio::time::interval(lim.heartbeat);
    ping.tick().await; // first tick is immediate
    let mut last_seen = Instant::now();

    loop {
        tokio::select! {
            () = state.shutdown.cancelled() => {
                let close = CloseFrame { code: 1001, reason: "server shutting down".into() };
                let _ = sink.send(Message::Close(Some(close))).await; // best effort
                break;
            }
            // Room → this client.
            msg = rx.recv() => match msg {
                Ok(text) => if sink.send(Message::Text(text.as_ref().into())).await.is_err() { break },
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    if sink.send(Message::Text(encode(&Event::Lagged { missed }).as_ref().into())).await.is_err() { break }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            // This client → room.
            incoming = stream.next() => {
                let Some(Ok(msg)) = incoming else { break }; // closed, or protocol error such as an oversized message
                last_seen = Instant::now();
                let reply = match msg {
                    Message::Text(t) => {
                        let text = t.as_str().trim();
                        if text.is_empty() || text.chars().count() > lim.max_text_chars {
                            Some(format!("message must be 1-{} characters", lim.max_text_chars))
                        } else if !bucket.try_take(Instant::now()) {
                            Some("rate limited".to_owned())
                        } else {
                            let _ = tx.send(encode(&Event::Message { from: name.clone(), text: text.to_owned() }));
                            None
                        }
                    }
                    Message::Binary(_) => Some("binary messages are not supported".to_owned()),
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => None, // pings are answered automatically
                };
                if let Some(reason) = reply
                    && sink.send(Message::Text(encode(&Event::Rejected { reason }).as_ref().into())).await.is_err()
                {
                    break;
                }
            }
            _ = ping.tick() => {
                if last_seen.elapsed() > lim.heartbeat * 2 {
                    break; // dead peer (e.g. network vanished without a FIN)
                }
                if sink.send(Message::Ping(Default::default())).await.is_err() { break }
            }
        }
    }
    drop(rx);
    let _ = tx.send(encode(&Event::Leave { name })); // fails only if the room is now empty
    state.leave(&room);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bucket_refills_and_caps() {
        let t0 = Instant::now();
        let mut b = TokenBucket::new(3, 2, t0);
        assert!((0..3).all(|_| b.try_take(t0)));
        assert!(!b.try_take(t0));
        assert!(
            b.try_take(t0 + Duration::from_millis(500)),
            "1 token after 0.5 s at 2/s"
        );
        assert!(!b.try_take(t0 + Duration::from_millis(500)));
        let later = t0 + Duration::from_secs(100);
        assert!((0..3).all(|_| b.try_take(later)), "refill capped at burst");
        assert!(!b.try_take(later));
    }

    #[test]
    fn identifiers() {
        assert!(valid_ident("general") && valid_ident("a_b-9"));
        assert!(
            !valid_ident("")
                && !valid_ident("has space")
                && !valid_ident(&"x".repeat(33))
                && !valid_ident("ü")
        );
    }
}
