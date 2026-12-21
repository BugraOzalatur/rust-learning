//! `rest-api serve | migrate | promote <email> | healthcheck`

use clap::{Parser, Subcommand};
use rest_api::config::{Config, Secret};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Parser)]
#[command(version, about = "Task-management REST API")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Run the HTTP server.
    Serve(Config),
    /// Apply pending migrations and exit (for a deploy step or init container).
    Migrate {
        /// Connection string.
        #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
        database_url: Secret,
    },
    /// Grant the admin role.
    Promote {
        /// Connection string.
        #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
        database_url: Secret,
        /// The user's email.
        email: String,
    },
    /// Exit 0 if `/health/live` answers 200 (for container HEALTHCHECK; no curl in the image).
    Healthcheck {
        /// Address of the running server.
        #[arg(long, default_value = "127.0.0.1:8080")]
        addr: SocketAddr,
    },
}

fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info"));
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
    let healthy = tokio::time::timeout(Duration::from_secs(2), probe).await??;
    anyhow::ensure!(healthy, "unhealthy");
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Healthcheck { addr } => healthcheck(addr).await,
        Cmd::Serve(cfg) => {
            init_logging();
            rest_api::serve(cfg).await
        }
        Cmd::Migrate { database_url } => {
            init_logging();
            let pool = sqlx::PgPool::connect(database_url.expose()).await?;
            rest_api::MIGRATOR.run(&pool).await?;
            tracing::info!("migrations applied");
            Ok(())
        }
        Cmd::Promote {
            database_url,
            email,
        } => {
            let pool = sqlx::PgPool::connect(database_url.expose()).await?;
            rest_api::promote(&pool, &email).await?;
            println!("promoted");
            Ok(())
        }
    }
}
