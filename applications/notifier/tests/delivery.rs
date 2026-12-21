//! End-to-end delivery against in-process webhook receivers.
use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use error_handling::Redacted;
use notifier::{Config, Event, Notifier, Subscriber, verify_signature};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const SECRET: &[u8] = b"test-only-secret"; // test fixture, not a real credential

#[derive(Default)]
struct Received {
    events: Mutex<Vec<(String, String)>>, // (id, topic)
    hits: AtomicU32,
}

/// Receiver answering with `statuses[n]` for the n-th request (then 200); verifies signatures.
async fn receiver(statuses: Vec<u16>, gate: Option<Arc<Notify>>) -> (reqwest::Url, Arc<Received>) {
    let rec = Arc::new(Received::default());
    let r = Arc::clone(&rec);
    let statuses = Arc::new(statuses);
    let app = Router::new().fallback(move |headers: HeaderMap, body: Bytes| {
        let (r, statuses, gate) = (Arc::clone(&r), Arc::clone(&statuses), gate.clone());
        async move {
            if let Some(g) = gate {
                g.notified().await; // hold the request until the test releases it
            }
            let n = r.hits.fetch_add(1, Ordering::SeqCst) as usize;
            let ts: u64 = headers["x-timestamp"]
                .to_str()
                .expect("ascii")
                .parse()
                .expect("number");
            let sig = headers["x-signature"].to_str().expect("ascii");
            assert!(verify_signature(SECRET, ts, &body, sig), "valid signature");
            let status = statuses.get(n).copied().unwrap_or(200);
            if status == 200 {
                let e: Event = serde_json::from_slice(&body).expect("event json");
                assert_eq!(headers["x-event-id"], e.id.as_str());
                r.events.lock().expect("lock").push((e.id, e.topic));
            }
            StatusCode::from_u16(status).expect("valid status")
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(l, app).await.expect("serve") });
    (format!("http://{addr}/hook").parse().expect("url"), rec)
}

fn sub(name: &str, url: reqwest::Url, patterns: &[&str]) -> Subscriber {
    Subscriber {
        name: name.into(),
        url,
        patterns: patterns.iter().map(|p| (*p).to_owned()).collect(),
        secret: Redacted::new(SECRET.to_vec()),
    }
}

fn fast() -> Config {
    Config {
        base_backoff: Duration::from_millis(5),
        max_backoff: Duration::from_millis(20),
        request_timeout: Duration::from_secs(2),
        ..Config::default()
    }
}

fn ev(id: &str, topic: &str) -> Event {
    Event {
        id: id.into(),
        topic: topic.into(),
        payload: serde_json::json!({"n": id}),
    }
}

async fn until(mut cond: impl FnMut() -> bool) {
    for _ in 0..500 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition not reached within 5 s");
}

#[tokio::test]
async fn routes_by_topic_in_order_with_signatures() {
    let (u1, orders) = receiver(vec![], None).await;
    let (u2, all) = receiver(vec![], None).await;
    let n = Notifier::start(
        fast(),
        vec![sub("orders", u1, &["orders.*"]), sub("audit", u2, &["#"])],
    )
    .unwrap();
    for (id, topic) in [
        ("1", "orders.created"),
        ("2", "users.created"),
        ("3", "orders.paid"),
        ("4", "orders.eu.created"),
    ] {
        n.publish(ev(id, topic)).unwrap();
    }
    until(|| all.events.lock().unwrap().len() == 4 && orders.events.lock().unwrap().len() == 2)
        .await;
    let got: Vec<String> = orders
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.0.clone())
        .collect();
    assert_eq!(got, ["1", "3"], "`*` is one segment; FIFO order");
    let got: Vec<String> = all
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.0.clone())
        .collect();
    assert_eq!(got, ["1", "2", "3", "4"]);
    assert!(n.shutdown(Duration::from_secs(2)).await);
}

#[tokio::test]
async fn retries_transient_failures_and_dead_letters_permanent_ones() {
    let (flaky, rf) = receiver(vec![503, 429, 200], None).await;
    let (broken, rb) = receiver(vec![400], None).await;
    let n = Notifier::start(
        fast(),
        vec![sub("flaky", flaky, &["#"]), sub("broken", broken, &["#"])],
    )
    .unwrap();
    assert_eq!(n.publish(ev("e1", "a.b")).unwrap().queued, 2);
    until(|| rf.events.lock().unwrap().len() == 1 && n.dead_letters().len() == 1).await;
    assert_eq!(rf.hits.load(Ordering::SeqCst), 3, "503 and 429 retried");
    assert_eq!(
        rb.hits.load(Ordering::SeqCst),
        1,
        "400 is permanent: not retried"
    );
    let d = &n.dead_letters()[0];
    assert_eq!(
        (d.subscriber.as_str(), d.reason.as_str(), d.attempts),
        ("broken", "HTTP 400", 1)
    );
    let s = n.stats();
    assert_eq!(s.subscribers[0], ("flaky".to_owned(), 1, 1, 3, 0));
    assert_eq!(s.subscribers[1], ("broken".to_owned(), 1, 0, 1, 1));
}

#[tokio::test]
async fn gives_up_after_max_attempts() {
    let (down, rd) = receiver(vec![500; 10], None).await;
    let cfg = Config {
        max_attempts: 3,
        ..fast()
    };
    let n = Notifier::start(cfg, vec![sub("down", down, &["#"])]).unwrap();
    n.publish(ev("x", "t")).unwrap();
    until(|| n.dead_letters().len() == 1).await;
    assert_eq!(rd.hits.load(Ordering::SeqCst), 3);
    assert_eq!(
        n.dead_letters()[0].reason,
        "gave up after 3 attempts: HTTP 500"
    );
}

#[tokio::test]
async fn slow_subscriber_is_isolated_and_overflow_is_dead_lettered() {
    let gate = Arc::new(Notify::new());
    let (slow, rs) = receiver(vec![], Some(Arc::clone(&gate))).await;
    let (fast_url, rf) = receiver(vec![], None).await;
    let cfg = Config {
        queue_capacity: 2,
        ..fast()
    };
    let n = Notifier::start(
        cfg,
        vec![sub("slow", slow, &["#"]), sub("fast", fast_url, &["#"])],
    )
    .unwrap();
    // Event 0 is picked up by the slow worker (blocked in the request); 1 and 2 fill its queue;
    // 3 and 4 overflow. The fast subscriber gets everything.
    n.publish(ev("0", "t")).unwrap();
    until(|| rf.events.lock().unwrap().len() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await; // let the slow worker take event 0 off its queue
    // Publish one at a time, letting the fast subscriber drain (its queue holds only 2 too).
    let mut dropped = 0;
    for i in 1..5 {
        dropped += n.publish(ev(&i.to_string(), "t")).unwrap().dropped;
        until(|| rf.events.lock().unwrap().len() == i + 1).await;
    }
    assert_eq!(
        dropped, 2,
        "only the slow subscriber overflowed (events 3 and 4)"
    );
    until(|| rf.events.lock().unwrap().len() == 5).await;
    assert_eq!(
        rs.hits.load(Ordering::SeqCst),
        0,
        "slow receiver still stuck, fast one unaffected"
    );
    let dead: Vec<_> = n
        .dead_letters()
        .into_iter()
        .map(|d| (d.subscriber, d.event.id, d.reason))
        .collect();
    assert_eq!(
        dead,
        [
            ("slow".into(), "3".into(), "queue full".into()),
            ("slow".into(), "4".into(), "queue full".into())
        ]
    );
    for _ in 0..3 {
        gate.notify_one();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    until(|| rs.events.lock().unwrap().len() == 3).await;
    let got: Vec<String> = rs
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.0.clone())
        .collect();
    assert_eq!(got, ["0", "1", "2"]);
}

#[tokio::test]
async fn duplicates_and_invalid_events_are_rejected() {
    let (u, r) = receiver(vec![], None).await;
    let n = Notifier::start(fast(), vec![sub("s", u, &["#"])]).unwrap();
    assert!(!n.publish(ev("same", "t")).unwrap().duplicate);
    assert!(n.publish(ev("same", "t")).unwrap().duplicate);
    assert_eq!(
        n.publish(ev("id", "Bad Topic")),
        Err(notifier::PublishError::Topic)
    );
    assert_eq!(n.publish(ev("", "t")), Err(notifier::PublishError::Id));
    until(|| r.events.lock().unwrap().len() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.hits.load(Ordering::SeqCst), 1, "delivered once");
    assert!(
        Notifier::start(
            fast(),
            vec![sub("bad", "http://x/".parse().unwrap(), &["a.#.b"])]
        )
        .is_err()
    );
}

#[tokio::test]
async fn shutdown_accounts_for_every_undelivered_event() {
    let gate = Arc::new(Notify::new());
    let (stuck, _) = receiver(vec![], Some(gate)).await;
    let n = Notifier::start(fast(), vec![sub("stuck", stuck, &["#"])]).unwrap();
    for i in 0..4 {
        n.publish(ev(&i.to_string(), "t")).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !n.shutdown(Duration::from_millis(100)).await,
        "the stuck delivery can't drain"
    );
    assert_eq!(
        n.publish(ev("late", "t")),
        Err(notifier::PublishError::ShuttingDown)
    );
    let mut reasons: Vec<String> = n.dead_letters().into_iter().map(|d| d.reason).collect();
    reasons.sort();
    assert_eq!(
        reasons,
        [
            "shutdown before delivery",
            "shutdown before delivery",
            "shutdown before delivery",
            "shutdown during delivery"
        ]
    );
}

#[tokio::test]
async fn http_api() {
    let (u, r) = receiver(vec![], None).await;
    let n = Notifier::start(fast(), vec![sub("s", u, &["orders.#"])]).unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, notifier::router(Arc::clone(&n))).into_future());
    let c = reqwest::Client::builder().no_proxy().build().unwrap();
    let resp = c
        .post(format!("{base}/events"))
        .json(&ev("h1", "orders.created"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(
        body,
        serde_json::json!({"queued": 1, "dropped": 0, "duplicate": false})
    );
    let bad = c
        .post(format!("{base}/events"))
        .json(&ev("h2", "NOPE"))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let malformed = c
        .post(format!("{base}/events"))
        .body("{not json")
        .header("content-type", "application/json")
        .send()
        .await
        .unwrap();
    assert!(malformed.status().is_client_error());
    until(|| r.events.lock().unwrap().len() == 1).await;
    let stats: serde_json::Value = c
        .get(format!("{base}/stats"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        stats["subscribers"][0],
        serde_json::json!(["s", 1, 1, 1, 0])
    );
}
