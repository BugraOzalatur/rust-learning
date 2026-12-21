//! `notifier --config subscribers.json [--listen 127.0.0.1:8090]`
//!
//! Config file (no secrets in it; each secret is read from the named environment variable):
//! ```json
//! [{"name": "billing", "url": "https://billing.internal/hooks", "patterns": ["orders.#"], "secret_env": "BILLING_HOOK_SECRET"}]
//! ```

use anyhow::Context;
use clap::Parser;
use error_handling::Redacted;
use notifier::{Config, Notifier, Subscriber};
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(version, about = "Webhook notification service")]
struct Cli {
    /// Subscribers file (JSON).
    #[arg(long)]
    config: PathBuf,
    /// Listen address.
    #[arg(long, default_value = "127.0.0.1:8090")]
    listen: SocketAddr,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SubscriberFile {
    name: String,
    url: String,
    patterns: Vec<String>,
    secret_env: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let text = std::fs::read_to_string(&cli.config)
        .with_context(|| format!("cannot read {}", cli.config.display()))?;
    let entries: Vec<SubscriberFile> =
        serde_json::from_str(&text).context("invalid subscribers file")?;
    let mut subs = Vec::new();
    for e in entries {
        let secret = std::env::var(&e.secret_env).with_context(|| {
            format!(
                "subscriber `{}`: environment variable {} is not set",
                e.name, e.secret_env
            )
        })?;
        anyhow::ensure!(
            secret.len() >= 16,
            "subscriber `{}`: secret must be at least 16 bytes",
            e.name
        );
        let url: reqwest::Url = e
            .url
            .parse()
            .with_context(|| format!("subscriber `{}`: invalid url", e.name))?;
        subs.push(Subscriber {
            name: e.name,
            url,
            patterns: e.patterns,
            secret: Redacted::new(secret.into_bytes()),
        });
    }
    let n = Notifier::start(Config::default(), subs)?;
    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    axum::serve(listener, notifier::router(std::sync::Arc::clone(&n)))
        .with_graceful_shutdown(async {
            // If the handler can't be installed, run until killed.
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
        })
        .await?;
    let drained = n.shutdown(Duration::from_secs(30)).await;
    let s = n.stats();
    eprintln!(
        "stopped (drained: {drained}); dead letters: {}",
        s.dead_letters
    );
    Ok(())
}
