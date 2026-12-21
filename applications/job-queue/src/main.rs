//! `jobs api | worker | migrate | healthcheck`

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use clap::{Args, Parser, Subcommand};
use job_queue::api::{self, ApiState};
use job_queue::metrics::WorkerMetrics;
use job_queue::retry::RetryPolicy;
use job_queue::store::Store;
use job_queue::worker::{Worker, WorkerConfig};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

/// A value that must not appear in logs or `Debug` output.
#[derive(Clone)]
struct Secret(String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}
impl std::str::FromStr for Secret {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(s.to_owned()))
    }
}

#[derive(Debug, Parser)]
#[command(version, about = "Distributed job system on PostgreSQL")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Args)]
struct Db {
    /// PostgreSQL connection string (contains a password: never logged).
    #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
    database_url: Secret,
    /// Maximum pooled connections.
    #[arg(long, env = "DB_MAX_CONNECTIONS", default_value_t = 10)]
    db_max_connections: u32,
    /// Seconds to wait for a pooled connection.
    #[arg(long, env = "DB_ACQUIRE_TIMEOUT_SECS", default_value_t = 3)]
    db_acquire_timeout_secs: u64,
}

impl Db {
    async fn connect(&self) -> anyhow::Result<Store> {
        Store::connect(
            &self.database_url.0,
            self.db_max_connections,
            Duration::from_secs(self.db_acquire_timeout_secs),
        )
        .await
        .map_err(|e| anyhow::anyhow!("cannot connect to the database: {e}")) // sqlx errors omit the password
    }
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Run the HTTP API.
    Api {
        #[command(flatten)]
        db: Db,
        /// Listen address.
        #[arg(long, env = "BIND", default_value = "0.0.0.0:8080")]
        bind: SocketAddr,
        /// Bearer token required on /v1/*. Unset: no authentication (private networks only).
        #[arg(long, env = "API_TOKEN", hide_env_values = true)]
        api_token: Option<Secret>,
        /// Seconds a request may take.
        #[arg(long, env = "REQUEST_TIMEOUT_SECS", default_value_t = 10)]
        request_timeout_secs: u64,
        /// Apply migrations at startup.
        #[arg(long, env = "RUN_MIGRATIONS", default_value_t = true, action = clap::ArgAction::Set)]
        run_migrations: bool,
        /// Seconds to finish in-flight requests at shutdown.
        #[arg(long, env = "SHUTDOWN_GRACE_SECS", default_value_t = 20)]
        shutdown_grace_secs: u64,
    },
    /// Run a worker.
    Worker(WorkerArgs),
    /// Apply pending migrations and exit.
    Migrate {
        #[command(flatten)]
        db: Db,
    },
    /// Exit 0 if `/health/live` answers 200 (container HEALTHCHECK; no curl in the image).
    Healthcheck {
        /// Address of the running process.
        #[arg(long, env = "HEALTHCHECK_ADDR", default_value = "127.0.0.1:8080")]
        addr: SocketAddr,
    },
}

#[derive(Debug, Args)]
struct WorkerArgs {
    #[command(flatten)]
    db: Db,
    /// Queues to serve, comma-separated, highest precedence first.
    #[arg(long, env = "QUEUES", default_value = "default", value_delimiter = ',')]
    queues: Vec<String>,
    /// Maximum jobs executing at once.
    #[arg(long, env = "CONCURRENCY", default_value_t = 8)]
    concurrency: usize,
    /// Lease seconds (renewed every third of it).
    #[arg(long, env = "LEASE_SECS", default_value_t = 30)]
    lease_secs: u64,
    /// Poll interval in milliseconds when no notification arrives.
    #[arg(long, env = "POLL_INTERVAL_MS", default_value_t = 1000)]
    poll_interval_ms: u64,
    /// Seconds between reaper runs.
    #[arg(long, env = "REAP_INTERVAL_SECS", default_value_t = 5)]
    reap_interval_secs: u64,
    /// Hard limit per attempt, in seconds.
    #[arg(long, env = "JOB_TIMEOUT_SECS", default_value_t = 300)]
    job_timeout_secs: u64,
    /// Cap of the first retry delay, in milliseconds.
    #[arg(long, env = "RETRY_BASE_MS", default_value_t = 1000)]
    retry_base_ms: u64,
    /// Cap of any retry delay, in seconds.
    #[arg(long, env = "RETRY_MAX_SECS", default_value_t = 300)]
    retry_max_secs: u64,
    /// Seconds for in-flight jobs to finish at shutdown.
    #[arg(long, env = "SHUTDOWN_GRACE_SECS", default_value_t = 20)]
    shutdown_grace_secs: u64,
    /// Days to keep succeeded and cancelled jobs (0 keeps them forever).
    #[arg(long, env = "RETENTION_DAYS", default_value_t = 7)]
    retention_days: u64,
    /// Address for /health/* and /metrics.
    #[arg(long, env = "METRICS_BIND", default_value = "0.0.0.0:9090")]
    metrics_bind: SocketAddr,
}

impl WorkerArgs {
    fn config(&self) -> anyhow::Result<WorkerConfig> {
        anyhow::ensure!(self.lease_secs >= 3, "LEASE_SECS must be at least 3");
        anyhow::ensure!(self.concurrency >= 1, "CONCURRENCY must be at least 1");
        for q in &self.queues {
            anyhow::ensure!(
                job_queue::job::valid_name(q, false),
                "invalid queue name {q:?}"
            );
        }
        // A random suffix keeps ids unique across restarts: a restarted process must not inherit
        // (and keep renewing) the leases of the jobs its previous incarnation was running.
        let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "worker".into());
        let suffix = uuid::Uuid::new_v4().simple().to_string();
        let mut cfg = WorkerConfig::new(&[]);
        cfg.id = format!("{host}-{}", &suffix[..8]);
        cfg.queues.clone_from(&self.queues);
        cfg.concurrency = self.concurrency;
        cfg.lease = Duration::from_secs(self.lease_secs);
        cfg.poll_interval = Duration::from_millis(self.poll_interval_ms.max(10));
        cfg.reap_interval = Duration::from_secs(self.reap_interval_secs.max(1));
        cfg.job_timeout = Duration::from_secs(self.job_timeout_secs.max(1));
        cfg.retry = RetryPolicy {
            base: Duration::from_millis(self.retry_base_ms),
            max: Duration::from_secs(self.retry_max_secs),
        };
        cfg.shutdown_grace = Duration::from_secs(self.shutdown_grace_secs);
        cfg.retention =
            (self.retention_days > 0).then(|| Duration::from_secs(self.retention_days * 86_400));
        Ok(cfg)
    }
}

fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    if std::env::var("LOG_FORMAT").is_ok_and(|f| f == "pretty") {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt()
            .json()
            .with_current_span(true)
            .with_env_filter(filter)
            .init();
    }
}

async fn healthcheck(addr: SocketAddr) -> anyhow::Result<()> {
    let probe = async {
        let mut s = tokio::net::TcpStream::connect(addr).await?;
        s.write_all(b"GET /health/live HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await?;
        let mut buf = [0u8; 32];
        let n = s.read(&mut buf).await?;
        anyhow::Ok(buf[..n].starts_with(b"HTTP/1.0 200") || buf[..n].starts_with(b"HTTP/1.1 200"))
    };
    anyhow::ensure!(
        tokio::time::timeout(Duration::from_secs(2), probe).await??,
        "unhealthy"
    );
    Ok(())
}

async fn run_api(
    store: Store,
    bind: SocketAddr,
    token: Option<Secret>,
    timeout: Duration,
    grace: Duration,
) -> anyhow::Result<()> {
    let state = ApiState::new(store.clone(), token.as_ref().map(|t| t.0.as_str()), timeout);
    let ready = Arc::clone(&state.ready);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(addr = %listener.local_addr()?, auth = token.is_some(), "API listening");
    let stopping = CancellationToken::new();
    let server = axum::serve(listener, api::router(state)).with_graceful_shutdown({
        let stopping = stopping.clone();
        async move {
            job_queue::shutdown_signal().await;
            tracing::info!("shutdown requested: draining");
            ready.store(false, Ordering::Relaxed);
            stopping.cancel();
        }
    });
    tokio::select! {
        r = server => r?,
        () = async { stopping.cancelled().await; tokio::time::sleep(grace).await } => {
            tracing::warn!("grace period over; dropping open connections");
        }
    }
    store.pool().close().await;
    tracing::info!("stopped");
    Ok(())
}

#[derive(Clone)]
struct Probe {
    metrics: Arc<WorkerMetrics>,
    ready: Arc<AtomicBool>,
}

async fn run_worker(args: WorkerArgs) -> anyhow::Result<()> {
    let cfg = args.config()?;
    let store = args.db.connect().await?;
    let worker = Worker::new(store.clone(), job_queue::handlers::demo_registry(), cfg);
    let probe = Probe {
        metrics: worker.metrics(),
        ready: Arc::new(AtomicBool::new(true)),
    };
    let app = Router::new()
        .route("/health/live", get(|| async { "ok" }))
        .route(
            "/health/ready",
            get(|State(p): State<Probe>| async move {
                if p.ready.load(Ordering::Relaxed) {
                    (StatusCode::OK, "ready")
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, "draining")
                }
            }),
        )
        .route(
            "/metrics",
            get(|State(p): State<Probe>| async move {
                (
                    [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
                    p.metrics.render(),
                )
                    .into_response()
            }),
        )
        .with_state(probe.clone());
    let listener = tokio::net::TcpListener::bind(args.metrics_bind).await?;
    let http_stop = CancellationToken::new();
    let http = tokio::spawn({
        let stop = http_stop.clone();
        async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(stop.cancelled_owned())
                .await
        }
    });
    let shutdown = CancellationToken::new();
    tokio::spawn({
        let shutdown = shutdown.clone();
        async move {
            job_queue::shutdown_signal().await;
            probe.ready.store(false, Ordering::Relaxed);
            shutdown.cancel();
        }
    });
    worker.run(shutdown).await;
    http_stop.cancel();
    http.await??;
    store.pool().close().await;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match Cli::parse().cmd {
        Cmd::Healthcheck { addr } => healthcheck(addr).await,
        Cmd::Migrate { db } => {
            init_logging();
            job_queue::MIGRATOR.run(db.connect().await?.pool()).await?;
            tracing::info!("migrations applied");
            Ok(())
        }
        Cmd::Api {
            db,
            bind,
            api_token,
            request_timeout_secs,
            run_migrations,
            shutdown_grace_secs,
        } => {
            init_logging();
            let store = db.connect().await?;
            if run_migrations {
                job_queue::MIGRATOR.run(store.pool()).await?;
            }
            run_api(
                store,
                bind,
                api_token,
                Duration::from_secs(request_timeout_secs),
                Duration::from_secs(shutdown_grace_secs),
            )
            .await
        }
        Cmd::Worker(args) => {
            init_logging();
            run_worker(args).await
        }
    }
}
