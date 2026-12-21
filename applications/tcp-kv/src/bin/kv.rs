//! `kv [--addr A] ping | get KEY | set KEY VALUE | del KEY`

use clap::{Parser, Subcommand};
use std::process::ExitCode;
use std::time::Duration;
use tcp_kv::protocol::{Request, Response};
use tcp_kv::{Client, ClientError};

#[derive(Debug, Parser)]
#[command(version, about = "Client for kv-server")]
struct Cli {
    /// Server address.
    #[arg(long, default_value = "127.0.0.1:7878")]
    addr: std::net::SocketAddr,
    /// Timeout per operation, in milliseconds.
    #[arg(long, default_value_t = 2000)]
    timeout_ms: u64,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Check the server.
    Ping,
    /// Read a key.
    Get {
        /// Key.
        key: String,
    },
    /// Store a value.
    Set {
        /// Key.
        key: String,
        /// Value.
        value: String,
    },
    /// Delete a key.
    Del {
        /// Key.
        key: String,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let req = match cli.cmd {
        Cmd::Ping => Request::Ping,
        Cmd::Get { key } => Request::Get(key.into_bytes()),
        Cmd::Set { key, value } => Request::Set(key.into_bytes(), value.into_bytes()),
        Cmd::Del { key } => Request::Del(key.into_bytes()),
    };
    let timeout = Duration::from_millis(cli.timeout_ms);
    let result = async { Client::connect(cli.addr, timeout).await?.call(&req).await }.await;
    match result {
        Ok(Response::Ok(Some(v))) => println!("{}", String::from_utf8_lossy(&v)),
        Ok(Response::Ok(None)) => println!("OK"),
        Ok(Response::NotFound) => {
            eprintln!("(not found)");
            return ExitCode::from(1);
        }
        Ok(Response::Error(m)) | Err(ClientError::Server(m)) => {
            eprintln!("server error: {m}");
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(3);
        }
    }
    ExitCode::SUCCESS
}
