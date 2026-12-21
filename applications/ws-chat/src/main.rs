//! `ws-chat [ADDR]`: serves on 127.0.0.1:3000 by default. Connect with any WebSocket client,
//! e.g. `websocat 'ws://127.0.0.1:3000/ws/general?name=alice'`.

use tokio_util::sync::CancellationToken;
use ws_chat::{AppState, Limits, app};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:3000".to_owned());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    let shutdown = CancellationToken::new();
    let state = AppState::new(Limits::default(), shutdown.clone());
    let signal = shutdown.clone();
    axum::serve(listener, app(state))
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await; // error = no signal support: run until killed
            eprintln!("shutting down: closing WebSocket connections");
            // WebSockets are long-lived: without this, graceful shutdown would wait for every client.
            signal.cancel();
        })
        .await?;
    eprintln!("stopped");
    Ok(())
}
