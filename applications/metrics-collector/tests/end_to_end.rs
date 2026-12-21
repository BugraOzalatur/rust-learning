//! UDP in, Prometheus text out; plus the histogram accuracy property.
use metrics_collector::Collector;
use metrics_collector::histogram::Histogram;
use metrics_collector::server::{Exporter, flush_loop, router, udp_loop};
use proptest::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn udp_to_prometheus() {
    let collector = Arc::new(Collector::new(4, 1000));
    let exporter = Arc::new(Exporter::default());
    let cancel = CancellationToken::new();
    let sock = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_addr = sock.local_addr().unwrap();
    let udp = tokio::spawn(udp_loop(sock, Arc::clone(&collector), cancel.clone()));
    let flush = tokio::spawn(flush_loop(
        Arc::clone(&collector),
        Arc::clone(&exporter),
        Duration::from_secs(3600),
        cancel.clone(),
    ));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http = format!("http://{}/metrics", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, router(Arc::clone(&exporter))).into_future());

    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client
        .send_to(
            b"orders.created:1|c|#region:eu\norders.created:2|c|#region:eu\nbad\n",
            udp_addr,
        )
        .await
        .unwrap();
    client.send_to(&[0xff, 0xfe, b':'], udp_addr).await.unwrap(); // not UTF-8
    // Loopback UDP is not guaranteed to deliver either; wait until both datagrams are counted.
    for _ in 0..200 {
        if collector
            .stats
            .packets
            .load(std::sync::atomic::Ordering::Relaxed)
            == 2
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    cancel.cancel(); // the flush loop publishes a final snapshot on shutdown
    udp.await.unwrap();
    flush.await.unwrap();
    let resp = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(&http)
        .send()
        .await
        .unwrap();
    assert!(
        resp.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain; version=0.0.4")
    );
    let body = resp.text().await.unwrap();
    assert!(
        body.contains("# TYPE orders_created counter\norders_created{region=\"eu\"} 3\n"),
        "{body}"
    );
    assert!(
        body.contains("collector_dropped{reason=\"parse\"} 2\n"),
        "bad line + non-UTF-8 datagram:\n{body}"
    );
}

proptest! {
    #[test]
    fn quantile_error_is_bounded(values in proptest::collection::vec(1e-3f64..1e9, 1..500), q in 0.0f64..=1.0) {
        let mut h = Histogram::default();
        for &v in &values {
            h.record(v);
        }
        let mut sorted = values.clone();
        sorted.sort_by(f64::total_cmp);
        #[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "test arithmetic")]
        let rank = ((q * sorted.len() as f64).ceil() as usize).max(1);
        let exact = sorted[rank - 1];
        let est = h.quantile(q).unwrap();
        prop_assert!((est - exact).abs() / exact <= 1.0 / 32.0 + 1e-9, "q={q} exact={exact} est={est}");
        prop_assert!(h.buckets() <= values.len());
    }
}
