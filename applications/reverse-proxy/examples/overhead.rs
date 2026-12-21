//! Latency and throughput: direct to an upstream vs through the proxy (all on localhost).
//! `cargo run --release -p reverse-proxy --example overhead`

use axum::Router;
use reverse_proxy::{Config, Proxy};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

async fn serve(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .expect("serve");
    });
    format!("http://{addr}")
}

async fn load(url: &str, clients: usize, per_client: usize) -> (Duration, Vec<Duration>) {
    let http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let start = Instant::now();
    let tasks: Vec<_> = (0..clients)
        .map(|_| {
            let (http, url) = (http.clone(), url.to_owned());
            tokio::spawn(async move {
                let mut lat = Vec::with_capacity(per_client);
                for _ in 0..per_client {
                    let t = Instant::now();
                    let r = http.get(&url).send().await.expect("send");
                    assert!(r.status().is_success());
                    r.bytes().await.expect("body");
                    lat.push(t.elapsed());
                }
                lat
            })
        })
        .collect();
    let mut all = Vec::new();
    for t in tasks {
        all.extend(t.await.expect("task"));
    }
    all.sort_unstable();
    (start.elapsed(), all)
}

fn pct(v: &[Duration], p: usize) -> Duration {
    v[(v.len() * p / 100).min(v.len() - 1)]
}

#[tokio::main]
async fn main() {
    let upstream = serve(Router::new().fallback(|| async { "hello from upstream" })).await;
    let proxy = Proxy::new(Config::new(vec![upstream.parse().expect("url")])).expect("proxy");
    let proxied = serve(proxy.router()).await;
    let (clients, per) = (32, 500);
    load(&upstream, 4, 100).await; // warm up connection pools
    load(&proxied, 4, 100).await;
    println!("{clients} concurrent clients × {per} GETs, 19-byte body, keep-alive");
    for (name, url) in [("direct", &upstream), ("proxied", &proxied)] {
        let (total, lat) = load(url, clients, per).await;
        #[expect(clippy::cast_precision_loss, reason = "display only")]
        let rps = lat.len() as f64 / total.as_secs_f64();
        println!(
            "{name:<8} {rps:>9.0} req/s   p50 {:>9.2?}   p99 {:>9.2?}",
            pct(&lat, 50),
            pct(&lat, 99)
        );
    }
}
