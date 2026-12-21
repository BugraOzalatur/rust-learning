//! `kv-server [--addr 127.0.0.1:7878]`: runs until Ctrl-C / SIGTERM.

use clap::Parser;
use tcp_kv::{Config, run};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(version, about = "TCP key-value server")]
struct Cli {
    /// Listen address.
    #[arg(long, default_value = "127.0.0.1:7878")]
    addr: std::net::SocketAddr,
    /// Maximum concurrent connections.
    #[arg(long, default_value_t = 256)]
    max_connections: usize,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let listener = tokio::net::TcpListener::bind(cli.addr).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    let stop = CancellationToken::new();
    let trigger = stop.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        eprintln!("shutting down");
        trigger.cancel();
    });
    run(
        listener,
        Config {
            max_connections: cli.max_connections,
            ..Config::default()
        },
        stop,
    )
    .await?;
    eprintln!("stopped");
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            },
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await; // fall back to Ctrl-C only
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await; // an error means no signal support: run until killed
    }
}
