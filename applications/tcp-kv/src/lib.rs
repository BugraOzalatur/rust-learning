//! TCP key-value server and client.
//!
//! Resource limits are explicit: connection count ([`Config::max_connections`]), frame size
//! ([`protocol::MAX_FRAME`]), total keys ([`Config::max_keys`]) and idle time
//! ([`Config::idle_timeout`]). Shutdown is graceful: stop accepting, let connections finish the
//! request in progress, wait up to a deadline.

pub mod protocol;

use protocol::{ProtoError, Request, Response, read_frame, write_frame};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Server limits.
#[derive(Debug, Clone)]
pub struct Config {
    /// Concurrent connections; more are accepted and immediately told "busy".
    pub max_connections: usize,
    /// Stored keys; `SET` of a new key beyond this fails.
    pub max_keys: usize,
    /// A connection with no request for this long is closed.
    pub idle_timeout: Duration,
    /// How long shutdown waits for open connections.
    pub shutdown_grace: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_connections: 256,
            max_keys: 100_000,
            idle_timeout: Duration::from_secs(60),
            shutdown_grace: Duration::from_secs(5),
        }
    }
}

type Db = Arc<Mutex<HashMap<Vec<u8>, Vec<u8>>>>;

fn handle(db: &Db, max_keys: usize, req: Request) -> Response {
    // std Mutex: held only for a HashMap operation, never across `.await`.
    // A poisoned lock (a panic while holding it) still holds a consistent map here.
    let mut map = db.lock().unwrap_or_else(PoisonError::into_inner);
    match req {
        Request::Ping => Response::Ok(Some(b"PONG".to_vec())),
        Request::Get(k) => map
            .get(&k)
            .map_or(Response::NotFound, |v| Response::Ok(Some(v.clone()))),
        Request::Set(k, v) => {
            if map.len() >= max_keys && !map.contains_key(&k) {
                return Response::Error("key limit reached".into());
            }
            map.insert(k, v);
            Response::Ok(None)
        }
        Request::Del(k) => map
            .remove(&k)
            .map_or(Response::NotFound, |_| Response::Ok(None)),
    }
}

async fn serve_conn(
    mut stream: TcpStream,
    db: Db,
    cfg: Arc<Config>,
    stop: CancellationToken,
) -> Result<(), ProtoError> {
    loop {
        let frame = tokio::select! {
            // Between requests, shutdown wins immediately.
            () = stop.cancelled() => return Ok(()),
            r = tokio::time::timeout(cfg.idle_timeout, read_frame(&mut stream)) => match r {
                Err(_elapsed) => return Ok(()), // idle: close quietly
                Ok(frame) => frame?,
            },
        };
        let Some(frame) = frame else { return Ok(()) }; // client closed
        let resp = match Request::decode(&frame) {
            Ok(req) => handle(&db, cfg.max_keys, req),
            Err(_) => Response::Error("malformed request".into()),
        };
        // A request that has been read is always answered, even during shutdown.
        write_frame(&mut stream, &resp.encode()).await?;
    }
}

/// Runs the server on `listener` until `stop` is cancelled, then drains connections.
///
/// # Errors
/// Accept errors that are not per-connection (e.g. the listener failing).
pub async fn run(
    listener: TcpListener,
    cfg: Config,
    stop: CancellationToken,
) -> std::io::Result<()> {
    let cfg = Arc::new(cfg);
    let db: Db = Arc::default();
    let permits = Arc::new(Semaphore::new(cfg.max_connections));
    let mut conns = JoinSet::new();
    loop {
        let (mut stream, _peer) = tokio::select! {
            () = stop.cancelled() => break,
            r = listener.accept() => match r {
                Ok(pair) => pair,
                // Per-connection failures (e.g. reset before accept) must not kill the server.
                Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => continue,
                Err(e) => return Err(e),
            },
            // Reap finished connection tasks so the JoinSet doesn't grow forever.
            Some(_) = conns.join_next(), if !conns.is_empty() => continue,
        };
        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
            // Over the limit: answer once and close, instead of queueing unboundedly.
            let _ = write_frame(&mut stream, &Response::Error("server busy".into()).encode()).await; // best effort
            continue;
        };
        let (db, cfg, stop) = (Arc::clone(&db), Arc::clone(&cfg), stop.clone());
        conns.spawn(async move {
            let _permit = permit; // released when the connection ends
            let _ = serve_conn(stream, db, cfg, stop).await; // per-connection errors only affect that client
        });
    }
    drop(listener); // stop accepting at the OS level
    let drained = tokio::time::timeout(cfg.shutdown_grace, async {
        while conns.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        conns.abort_all();
    }
    Ok(())
}

/// A client connection. Every call has a timeout.
#[derive(Debug)]
pub struct Client {
    stream: TcpStream,
    timeout: Duration,
}

/// Client errors.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// Connect or request timed out.
    #[error("timed out")]
    Timeout,
    /// Server answered with an error.
    #[error("server error: {0}")]
    Server(String),
    /// Server closed the connection.
    #[error("connection closed by server")]
    Closed,
    /// Protocol or I/O failure.
    #[error(transparent)]
    Proto(#[from] ProtoError),
}

impl Client {
    /// Connects with a timeout.
    ///
    /// # Errors
    /// [`ClientError::Timeout`] or I/O errors.
    pub async fn connect(addr: SocketAddr, timeout: Duration) -> Result<Self, ClientError> {
        let stream = tokio::time::timeout(timeout, TcpStream::connect(addr))
            .await
            .map_err(|_| ClientError::Timeout)?
            .map_err(ProtoError::Io)?;
        stream.set_nodelay(true).map_err(ProtoError::Io)?; // small request/response messages: avoid Nagle delays
        Ok(Self { stream, timeout })
    }

    /// Sends a request and waits for its response.
    ///
    /// # Errors
    /// Timeout, closed connection, server error or protocol errors.
    pub async fn call(&mut self, req: &Request) -> Result<Response, ClientError> {
        let payload = req.encode()?;
        let fut = async {
            write_frame(&mut self.stream, &payload).await?;
            read_frame(&mut self.stream).await
        };
        let frame = tokio::time::timeout(self.timeout, fut)
            .await
            .map_err(|_| ClientError::Timeout)??;
        match Response::decode(&frame.ok_or(ClientError::Closed)?)? {
            Response::Error(m) => Err(ClientError::Server(m)),
            r => Ok(r),
        }
    }
}
