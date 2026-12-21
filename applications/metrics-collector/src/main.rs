//! `collectord --udp 127.0.0.1:8125 --http 127.0.0.1:9102 --flush-secs 10`

use clap::Parser;
use metrics_collector::Collector;
use metrics_collector::server::{Exporter, flush_loop, router, udp_loop};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "StatsD-style metrics collector with Prometheus export"
)]
struct Cli {
    /// UDP ingest address.
    #[arg(long, default_value = "127.0.0.1:8125")]
    udp: SocketAddr,
    /// HTTP address for /metrics.
    #[arg(long, default_value = "127.0.0.1:9102")]
    http: SocketAddr,
    /// Flush (histogram window) interval in seconds.
    #[arg(long, default_value_t = 10)]
    flush_secs: u64,
    /// Maximum distinct series.
    #[arg(long, default_value_t = 100_000)]
    max_series: usize,
    /// Aggregation shards.
    #[arg(long, default_value_t = 16)]
    shards: usize,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    anyhow::ensure!(cli.flush_secs > 0, "--flush-secs must be at least 1");
    let collector = Arc::new(Collector::new(cli.shards, cli.max_series));
    let exporter = Arc::new(Exporter::default());
    let cancel = CancellationToken::new();
    let socket = tokio::net::UdpSocket::bind(cli.udp).await?;
    let listener = tokio::net::TcpListener::bind(cli.http).await?;
    eprintln!(
        "udp {} · http {}/metrics",
        socket.local_addr()?,
        listener.local_addr()?
    );
    let udp = tokio::spawn(udp_loop(socket, Arc::clone(&collector), cancel.clone()));
    let flush = tokio::spawn(flush_loop(
        Arc::clone(&collector),
        Arc::clone(&exporter),
        Duration::from_secs(cli.flush_secs),
        cancel.clone(),
    ));
    let stop = cancel.clone();
    axum::serve(listener, router(exporter))
        .with_graceful_shutdown(async move {
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await; // no signal handler: run until killed
            }
            stop.cancel();
        })
        .await?;
    cancel.cancel();
    udp.await?;
    flush.await?;
    Ok(())
}
