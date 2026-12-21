//! Self-contained load test: PostgreSQL 17 in Docker + the app in-process, release build.
//! `cargo run --release --example load` (needs Docker).

use rest_api::config::{Config, Secret};
use serde_json::json;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::ImageExt;
use testcontainers_modules::testcontainers::runners::AsyncRunner;

async fn run(
    name: &str,
    clients: usize,
    per_client: usize,
    make: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder + Send + Sync + Clone + 'static,
) {
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let start = Instant::now();
    let tasks: Vec<_> = (0..clients)
        .map(|_| {
            let (http, make) = (http.clone(), make.clone());
            tokio::spawn(async move {
                let mut lat = Vec::with_capacity(per_client);
                for _ in 0..per_client {
                    let t = Instant::now();
                    let r = make(&http).send().await.expect("send");
                    assert!(r.status().is_success(), "{}", r.status());
                    r.bytes().await.expect("body");
                    lat.push(t.elapsed());
                }
                lat
            })
        })
        .collect();
    let mut all: Vec<Duration> = Vec::new();
    for t in tasks {
        all.extend(t.await.expect("task"));
    }
    let total = start.elapsed();
    all.sort_unstable();
    let pct = |p: usize| all[(all.len() * p / 100).min(all.len() - 1)];
    #[expect(clippy::cast_precision_loss, reason = "display only")]
    let rps = all.len() as f64 / total.as_secs_f64();
    println!(
        "{name:<28} {clients:>3} clients  {rps:>8.0} req/s  p50 {:>9.2?}  p99 {:>9.2?}",
        pct(50),
        pct(99)
    );
}

#[tokio::main]
async fn main() {
    let pg = Postgres::default()
        .with_tag("17-alpine")
        .start()
        .await
        .expect("docker postgres");
    let url = format!(
        "postgres://postgres:postgres@{}:{}/postgres",
        pg.get_host().await.expect("host"),
        pg.get_host_port_ipv4(5432).await.expect("port")
    );
    let cfg = Config {
        database_url: Secret::new(url),
        bind: "127.0.0.1:0".parse().expect("addr"),
        db_max_connections: 10,
        db_acquire_timeout_secs: 3,
        request_timeout_secs: 10,
        session_ttl_hours: 24,
        trust_forwarded_for: false,
        rate_limit_per_sec: 1_000_000,
        auth_rate_limit_per_min: 1_000_000,
        password_hash_concurrency: 4,
        run_migrations: true,
        shutdown_grace_secs: 1,
    };
    let state = rest_api::build_state(&cfg).await.expect("state");
    let listener = tokio::net::TcpListener::bind(cfg.bind).await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        axum::serve(
            listener,
            rest_api::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("serve");
    });

    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let creds = json!({"email": "load@example.com", "password": "correct horse battery"});
    http.post(format!("{base}/v1/auth/register"))
        .json(&creds)
        .send()
        .await
        .expect("register");
    let login: serde_json::Value = http
        .post(format!("{base}/v1/auth/login"))
        .json(&creds)
        .send()
        .await
        .expect("login")
        .json()
        .await
        .expect("json");
    let token = login["token"].as_str().expect("token").to_owned();
    for i in 0..1000 {
        http.post(format!("{base}/v1/tasks"))
            .bearer_auth(&token)
            .json(&json!({"title": format!("seed {i}")}))
            .send()
            .await
            .expect("seed");
    }
    println!("PostgreSQL 17 (Docker), pool 10, 1 000 seeded tasks; warm-up excluded");
    let (b, t) = (base.clone(), token.clone());
    run("warm-up", 8, 50, move |h| {
        h.get(format!("{b}/v1/tasks?limit=20")).bearer_auth(&t)
    })
    .await;
    let (b, t) = (base.clone(), token.clone());
    run("GET /v1/tasks?limit=20", 32, 300, move |h| {
        h.get(format!("{b}/v1/tasks?limit=20")).bearer_auth(&t)
    })
    .await;
    let (b, t) = (base.clone(), token.clone());
    run("POST /v1/tasks", 32, 100, move |h| {
        h.post(format!("{b}/v1/tasks"))
            .bearer_auth(&t)
            .json(&json!({"title": "load"}))
    })
    .await;
    let b = base.clone();
    let c = creds.clone();
    run("POST /v1/auth/login (Argon2)", 8, 10, move |h| {
        h.post(format!("{b}/v1/auth/login")).json(&c)
    })
    .await;
    run("GET /health/live", 32, 300, move |h| {
        h.get(format!("{base}/health/live"))
    })
    .await;
}
