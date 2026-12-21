//! Network side: UDP ingest loop, periodic flush, `/metrics` endpoint.

use crate::Collector;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;

/// Largest datagram accepted (UDP payload limit).
pub const MAX_DATAGRAM: usize = 65_507;

/// The most recently flushed exposition, served to scrapers. Scrapes never trigger a flush,
/// so concurrent scrapers all see the same window.
#[derive(Debug, Default)]
pub struct Exporter {
    latest: RwLock<Arc<str>>,
}

impl Exporter {
    /// Replaces the served text.
    pub fn publish(&self, text: String) {
        *self.latest.write().unwrap_or_else(PoisonError::into_inner) = Arc::from(text);
    }

    /// Current text (cheap `Arc` clone).
    #[must_use]
    pub fn current(&self) -> Arc<str> {
        Arc::clone(&self.latest.read().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Receives datagrams until cancelled. Never blocks on aggregation for long: each line takes
/// one short shard lock. Non-UTF-8 datagrams count as parse errors.
pub async fn udp_loop(socket: UdpSocket, collector: Arc<Collector>, cancel: CancellationToken) {
    let mut buf = vec![0u8; MAX_DATAGRAM];
    loop {
        let n = tokio::select! {
            () = cancel.cancelled() => return,
            r = socket.recv(&mut buf) => match r {
                Ok(n) => n,
                Err(_) => continue, // e.g. ICMP-induced errors on some platforms; keep serving
            },
        };
        match std::str::from_utf8(&buf[..n]) {
            Ok(text) => collector.ingest(text),
            Err(_) => {
                collector.stats.packets.fetch_add(1, Ordering::Relaxed);
                collector.stats.parse_errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Flushes every `every` until cancelled, then once more so the last window isn't lost.
pub async fn flush_loop(
    collector: Arc<Collector>,
    exporter: Arc<Exporter>,
    every: Duration,
    cancel: CancellationToken,
) {
    let mut tick = tokio::time::interval(every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await; // the first tick completes immediately
    loop {
        tokio::select! {
            () = cancel.cancelled() => {
                exporter.publish(collector.flush());
                return;
            }
            _ = tick.tick() => exporter.publish(collector.flush()),
        }
    }
}

/// `GET /metrics` in the Prometheus text format.
pub fn router(exporter: Arc<Exporter>) -> axum::Router {
    use axum::http::header::CONTENT_TYPE;
    axum::Router::new()
        .route(
            "/metrics",
            axum::routing::get(
                |axum::extract::State(e): axum::extract::State<Arc<Exporter>>| async move {
                    (
                        [(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
                        e.current().to_string(),
                    )
                },
            ),
        )
        .with_state(exporter)
}
