//! Binary: configuration, logging, server lifecycle. The app itself is in `lib.rs`.

use std::net::SocketAddr;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    // RUST_LOG=info,my_api=debug, etc. Defaults to `info`.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let addr: SocketAddr = match std::env::var("APP_ADDR") {
        Ok(v) => v.parse().map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("APP_ADDR: {e}"))
        })?,
        Err(_) => SocketAddr::from(([127, 0, 0, 1], 3000)),
    };

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    axum::serve(listener, my_api::router(my_api::AppState::default()))
        .with_graceful_shutdown(my_api::shutdown_signal())
        .await?;
    tracing::info!("shut down cleanly");
    Ok(())
}
