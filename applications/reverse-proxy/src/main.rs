//! `rproxy --listen 127.0.0.1:8080 --upstream http://127.0.0.1:3000 --upstream http://127.0.0.1:3001`

use clap::Parser;
use reverse_proxy::{Config, Proxy};
use std::net::SocketAddr;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(version, about = "HTTP reverse proxy")]
struct Cli {
    /// Listen address.
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: SocketAddr,
    /// Backend base URL (repeat for load balancing).
    #[arg(long = "upstream", required = true)]
    upstreams: Vec<reqwest::Url>,
    /// Seconds until upstream response headers must arrive.
    #[arg(long, default_value_t = 30)]
    timeout_secs: u64,
    /// Largest request body in bytes.
    #[arg(long, default_value_t = 1 << 20)]
    max_body: usize,
    /// Concurrent requests before answering 503.
    #[arg(long, default_value_t = 1024)]
    max_concurrency: usize,
    /// Seconds to let in-flight requests finish after Ctrl-C.
    #[arg(long, default_value_t = 30)]
    grace_secs: u64,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut cfg = Config::new(cli.upstreams);
    cfg.response_timeout = Duration::from_secs(cli.timeout_secs);
    cfg.max_body = cli.max_body;
    cfg.max_concurrency = cli.max_concurrency;
    let proxy = Proxy::new(cfg)?;
    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    eprintln!(
        "proxying {} -> {:?}",
        listener.local_addr()?,
        proxy
            .status()
            .iter()
            .map(|s| s.url.as_str())
            .collect::<Vec<_>>()
    );

    let shutdown = CancellationToken::new();
    let signal = shutdown.clone();
    tokio::spawn(async move {
        // If the handler can't be installed, keep running; the process can still be killed.
        if tokio::signal::ctrl_c().await.is_ok() {
            eprintln!("shutting down: no new connections, finishing in-flight requests");
            signal.cancel();
        }
    });
    let server = axum::serve(
        listener,
        proxy
            .router()
            .into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown.clone().cancelled_owned());
    let grace = Duration::from_secs(cli.grace_secs);
    tokio::select! {
        r = server => r?,
        () = async { shutdown.cancelled().await; tokio::time::sleep(grace).await } => {
            eprintln!("grace period over; dropping remaining connections");
        }
    }
    Ok(())
}
