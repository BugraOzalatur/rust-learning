//! Process lifecycle: config → logging → serve → signal → drain (bounded) → exit.
//!
//! `my-service healthcheck` is a tiny HTTP probe for container `HEALTHCHECK`s, so the
//! runtime image needs no shell, curl or wget.

use my_service::{AppState, config::Config, router};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck();
    }
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("configuration error: {e}");
            return ExitCode::from(78); // EX_CONFIG
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "cannot start runtime");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(serve(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "server failed");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config) -> std::io::Result<()> {
    let state = AppState::new(&config.service_name);
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    tracing::info!(addr = %listener.local_addr()?, service = %config.service_name, "listening");

    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, router(state.clone(), config.request_timeout))
        .with_graceful_shutdown(async {
            // An error only means the sender was dropped, which also means "stop".
            let _ = stop_rx.await;
        });
    let mut handle = tokio::spawn(server.into_future());

    tokio::select! {
        res = &mut handle => return flatten(res), // server stopped on its own (error)
        () = shutdown_signal() => {}
    }
    // 1) Fail readiness so the load balancer drains us. 2) Stop accepting; finish in-flight
    // requests. 3) Give up after the grace period instead of hanging until SIGKILL.
    state.ready.store(false, Ordering::Release);
    let _ = stop_tx.send(()); // Err only if the server already exited; handled below.
    match tokio::time::timeout(config.shutdown_grace, &mut handle).await {
        Ok(res) => {
            tracing::info!("drained cleanly");
            flatten(res)
        }
        Err(_) => {
            tracing::warn!(
                grace_secs = config.shutdown_grace.as_secs(),
                "grace period elapsed; aborting in-flight requests"
            );
            handle.abort();
            Ok(())
        }
    }
}

fn flatten(res: Result<std::io::Result<()>, tokio::task::JoinError>) -> std::io::Result<()> {
    res.map_err(std::io::Error::other)?
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {},
                    _ = term.recv() => {},
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "cannot install SIGTERM handler; Ctrl-C only");
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
    tracing::info!("shutdown signal received");
}

/// Blocking probe of `GET /health` on the configured port. Exit 0 if it answers 200.
fn healthcheck() -> ExitCode {
    use std::io::{Read, Write};
    use std::time::Duration;
    let port = Config::from_env().map_or(8080, |c| c.addr.port());
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let probe = || -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut head = [0u8; 12];
        s.read_exact(&mut head)?;
        Ok(head.starts_with(b"HTTP/1.1 200"))
    };
    match probe() {
        Ok(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
