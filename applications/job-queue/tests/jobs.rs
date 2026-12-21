//! End-to-end tests against PostgreSQL 17 in Docker (testcontainers), with real workers and the
//! real API on a socket. `SKIP_DOCKER_TESTS=1` skips them explicitly.
//!
//! Timing uses real clocks: leases, backoff and scheduling are computed by PostgreSQL's `now()`,
//! which Tokio's paused clock cannot control. Intervals are short (lease 1 s, reap 200 ms) and
//! every wait is a bounded poll on observable state, never a fixed sleep followed by an assert.

use job_queue::api::{self, ApiState};
use job_queue::job::{Job, JobError, NewJob, Status};
use job_queue::metrics::WorkerMetrics;
use job_queue::retry::RetryPolicy;
use job_queue::store::{CancelOutcome, Store, Submitted};
use job_queue::worker::{Registry, Worker, WorkerConfig};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Env {
    store: Store,
    _pg: ContainerAsync<Postgres>,
}

fn skip() -> bool {
    let skip = std::env::var("SKIP_DOCKER_TESTS").is_ok_and(|v| v == "1");
    if skip {
        eprintln!("SKIP_DOCKER_TESTS=1: skipping a Docker-backed test");
    }
    skip
}

async fn env() -> Env {
    // Worker logs appear in the output of failing tests only (the test writer is captured).
    let _ = tracing_subscriber::fmt()
        .with_test_writer()
        .with_env_filter("info,sqlx=warn")
        .try_init(); // already set by another test
    // ANCHOR: testcontainers
    let pg = Postgres::default()
        .with_tag("17-alpine")
        .start()
        .await
        .expect("start postgres (is Docker running? set SKIP_DOCKER_TESTS=1 to skip)");
    // ANCHOR_END: testcontainers
    let url = format!(
        "postgres://postgres:postgres@{}:{}/postgres",
        pg.get_host().await.expect("host"),
        pg.get_host_port_ipv4(5432).await.expect("port")
    );
    let store = Store::connect(&url, 20, Duration::from_secs(5))
        .await
        .expect("connect");
    job_queue::MIGRATOR
        .run(store.pool())
        .await
        .expect("migrate");
    Env { store, _pg: pg }
}

fn fast(concurrency: usize) -> WorkerConfig {
    let mut c = WorkerConfig::new(&["default"]);
    c.concurrency = concurrency;
    c.lease = Duration::from_secs(1);
    c.poll_interval = Duration::from_millis(100);
    c.reap_interval = Duration::from_millis(200);
    c.job_timeout = Duration::from_secs(5);
    c.retry = RetryPolicy {
        base: Duration::from_millis(20),
        max: Duration::from_millis(100),
    };
    c.shutdown_grace = Duration::from_secs(2);
    c.retention = None;
    c
}

struct Running {
    stop: CancellationToken,
    handle: JoinHandle<()>,
    metrics: Arc<WorkerMetrics>,
}

fn start(store: &Store, registry: Registry, cfg: WorkerConfig) -> Running {
    let worker = Worker::new(store.clone(), registry, cfg);
    let metrics = worker.metrics();
    let stop = CancellationToken::new();
    let handle = tokio::spawn(worker.run(stop.clone()));
    Running {
        stop,
        handle,
        metrics,
    }
}

impl Running {
    async fn shutdown(self) -> Arc<WorkerMetrics> {
        self.stop.cancel();
        tokio::time::timeout(Duration::from_secs(10), self.handle)
            .await
            .expect("worker stops")
            .expect("join");
        self.metrics
    }
}

// ANCHOR: eventually
async fn eventually<F, Fut>(what: &str, timeout: Duration, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let deadline = Instant::now() + timeout;
    while !f().await {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
// ANCHOR_END: eventually

async fn get(store: &Store, id: Uuid) -> Job {
    store.get(id).await.expect("get").expect("exists")
}

async fn until_status(store: &Store, id: Uuid, status: Status) -> Job {
    eventually(
        &format!("{id} to be {status:?}"),
        Duration::from_secs(15),
        || async { get(store, id).await.status == status },
    )
    .await;
    get(store, id).await
}

async fn submit(store: &Store, job: NewJob) -> Uuid {
    match store.submit(&job).await.expect("submit") {
        Submitted::Created(j) | Submitted::Existing(j) => j.id,
    }
}

fn new(kind: &str, payload: Value) -> NewJob {
    NewJob::new("default", kind, payload)
}

async fn serve_api(store: &Store, token: Option<&str>) -> (String, reqwest::Client) {
    let state = ApiState::new(store.clone(), token, Duration::from_secs(5));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        axum::serve(listener, api::router(state))
            .await
            .expect("serve");
    });
    (
        base,
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client"),
    )
}

#[test]
fn openapi_documents_exactly_the_routes() {
    let spec: Value = serde_json::from_str(api::OPENAPI).expect("valid JSON");
    let mut documented = HashSet::new();
    for (path, ops) in spec["paths"].as_object().expect("paths") {
        for method in ops.as_object().expect("ops").keys() {
            documented.insert((method.to_uppercase(), path.clone()));
        }
    }
    let routed: HashSet<_> = api::ROUTES
        .iter()
        .map(|(m, p)| ((*m).to_owned(), (*p).to_owned()))
        .collect();
    assert_eq!(documented, routed);
}

#[tokio::test]
async fn api_submit_process_inspect_and_validate() {
    if skip() {
        return;
    }
    let e = env().await;
    let w = start(&e.store, job_queue::handlers::demo_registry(), fast(4));
    let (base, http) = serve_api(&e.store, None).await;

    let r = http
        .post(format!("{base}/v1/jobs"))
        .json(&json!({"kind": "echo", "payload": {"n": 7}}))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::CREATED);
    let location = r.headers()["location"].to_str().expect("ascii").to_owned();
    let job: Value = r.json().await.expect("json");
    assert_eq!(
        (job["status"].as_str(), job["queue"].as_str()),
        (Some("queued"), Some("default"))
    );
    let id: Uuid = job["id"].as_str().expect("id").parse().expect("uuid");
    assert_eq!(location, format!("/v1/jobs/{id}"));

    until_status(&e.store, id, Status::Succeeded).await;
    let done: Value = http
        .get(format!("{base}{location}"))
        .send()
        .await
        .expect("send")
        .json()
        .await
        .expect("json");
    assert_eq!(
        (done["result"].clone(), done["attempts"].as_i64()),
        (json!({"n": 7}), Some(1))
    );
    assert!(done["finished_at"].is_string() && done["locked_by"].is_null());

    let stats: Value = http
        .get(format!("{base}/v1/stats"))
        .send()
        .await
        .expect("send")
        .json()
        .await
        .expect("json");
    assert_eq!(
        stats["counts"],
        json!([{"queue": "default", "status": "succeeded", "count": 1}])
    );
    let metrics = http
        .get(format!("{base}/metrics"))
        .send()
        .await
        .expect("send")
        .text()
        .await
        .expect("text");
    assert!(
        metrics.contains("jobs_queue_jobs{queue=\"default\",status=\"succeeded\"} 1\n"),
        "{metrics}"
    );

    // Validation reports every field; malformed input is 400; oversize is 413.
    let r = http
        .post(format!("{base}/v1/jobs"))
        .json(&json!({"kind": "Bad Kind", "queue": "UPPER", "max_attempts": 0}))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let v: Value = r.json().await.expect("json");
    let fields: Vec<&str> = v["error"]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .filter_map(|f| f["field"].as_str())
        .collect();
    assert_eq!(fields, ["queue", "kind", "max_attempts"]);
    let r = http
        .post(format!("{base}/v1/jobs"))
        .json(&json!({"kind": "echo", "status": "succeeded"}))
        .send()
        .await
        .expect("send");
    assert_eq!(
        r.status(),
        StatusCode::BAD_REQUEST,
        "unknown fields are rejected"
    );
    let big = "x".repeat(api::MAX_BODY);
    let r = http
        .post(format!("{base}/v1/jobs"))
        .json(&json!({"kind": "echo", "payload": big}))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
    for (path, code) in [
        ("/v1/jobs/not-a-uuid", 400),
        ("/v1/jobs?status=bogus", 422),
        ("/v1/jobs?limit=0", 422),
        ("/v1/jobs?cursor=zzz", 422),
        ("/nope", 404),
    ] {
        let r = http
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("send");
        assert_eq!(r.status().as_u16(), code, "{path}");
        let v: Value = r.json().await.expect("JSON error body");
        assert!(v["error"]["code"].is_string(), "{path}");
    }
    let r = http
        .get(format!("{base}/v1/jobs/{}", Uuid::new_v4()))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    // Keyset pagination over a queue no worker serves: 5 jobs, pages of 2, newest first.
    for i in 0..5 {
        submit(&e.store, NewJob::new("parked", "echo", json!(i))).await;
    }
    let (mut seen, mut cursor, mut pages) = (Vec::new(), None::<String>, 0);
    loop {
        let mut url = format!("{base}/v1/jobs?queue=parked&limit=2");
        if let Some(c) = &cursor {
            url.push_str(&format!("&cursor={c}"));
        }
        let page: Value = http
            .get(url)
            .send()
            .await
            .expect("send")
            .json()
            .await
            .expect("json");
        pages += 1;
        seen.extend(
            page["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|j| j["payload"].as_i64().expect("n")),
        );
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    assert_eq!((pages, seen), (3, vec![4, 3, 2, 1, 0]));
    w.shutdown().await;
}

#[tokio::test]
async fn idempotency_keys_deduplicate_submissions() {
    if skip() {
        return;
    }
    let e = env().await;
    let (base, http) = serve_api(&e.store, None).await;
    let post = |key: &'static str, body: Value| {
        let (http, base) = (http.clone(), base.clone());
        async move {
            let r = http
                .post(format!("{base}/v1/jobs"))
                .header("idempotency-key", key)
                .json(&body)
                .send()
                .await
                .expect("send");
            let status = r.status();
            (status, r.json::<Value>().await.expect("json"))
        }
    };
    let (s1, j1) = post(
        "order-42",
        json!({"kind": "echo", "payload": {"order": 42}}),
    )
    .await;
    let (s2, j2) = post(
        "order-42",
        json!({"kind": "echo", "payload": {"order": 42}}),
    )
    .await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(j1["id"], j2["id"]);
    let (s3, _) = post(
        "order-42",
        json!({"kind": "echo", "payload": {"order": 43}}),
    )
    .await;
    assert_eq!(s3, StatusCode::CONFLICT, "same key, different request");
    let (s4, j4) = post(
        "order-42",
        json!({"queue": "other", "kind": "echo", "payload": {"order": 42}}),
    )
    .await;
    assert_eq!(s4, StatusCode::CREATED, "keys are scoped per queue");
    assert_ne!(j4["id"], j1["id"]);

    // Concurrent duplicates: exactly one insert wins, everyone gets the same job.
    let racers: Vec<_> = (0..16)
        .map(|_| tokio::spawn(post("race", json!({"kind": "echo"}))))
        .collect();
    let mut created = 0;
    let mut ids = HashSet::new();
    for r in racers {
        let (s, j) = r.await.expect("join");
        created += usize::from(s == StatusCode::CREATED);
        assert!(s == StatusCode::CREATED || s == StatusCode::OK, "{s}");
        ids.insert(j["id"].as_str().expect("id").to_owned());
    }
    assert_eq!((created, ids.len()), (1, 1));
}

#[tokio::test]
async fn api_token_is_enforced_when_configured() {
    if skip() {
        return;
    }
    let e = env().await;
    // A test-only value, not a credential.
    let (base, http) = serve_api(&e.store, Some("test-token-not-a-secret")).await;
    let r = http
        .get(format!("{base}/v1/jobs"))
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(r.headers()["www-authenticate"], "Bearer");
    let r = http
        .get(format!("{base}/v1/jobs"))
        .bearer_auth("wrong")
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let r = http
        .get(format!("{base}/v1/jobs"))
        .bearer_auth("test-token-not-a-secret")
        .send()
        .await
        .expect("send");
    assert_eq!(r.status(), StatusCode::OK);
    for open in ["/health/live", "/health/ready", "/openapi.json"] {
        assert_eq!(
            http.get(format!("{base}{open}"))
                .send()
                .await
                .expect("send")
                .status(),
            StatusCode::OK,
            "{open}"
        );
    }
}

#[tokio::test]
async fn retries_back_off_then_dead_letter_and_can_be_retried() {
    if skip() {
        return;
    }
    let e = env().await;
    let mut reg = job_queue::handlers::demo_registry();
    reg.register("always", |_| async {
        Err::<Value, _>(JobError::Retryable("dependency down".into()))
    });
    let w = start(&e.store, reg, fast(4));

    let flaky = submit(&e.store, new("flaky", json!({"fail_times": 2}))).await;
    let mut always = new("always", Value::Null);
    always.max_attempts = 3;
    let always = submit(&e.store, always).await;
    let permanent = submit(&e.store, new("fail", Value::Null)).await;
    let unknown = submit(&e.store, new("no-such-kind", Value::Null)).await;

    let j = until_status(&e.store, flaky, Status::Succeeded).await;
    assert_eq!(
        (j.attempts, j.result),
        (3, Some(json!({"succeeded_on_attempt": 3})))
    );
    assert_eq!(
        j.last_error.as_deref(),
        Some("simulated failure on attempt 2"),
        "history of the last failure is kept"
    );
    let j = until_status(&e.store, always, Status::Dead).await;
    assert_eq!(j.attempts, 3);
    assert_eq!(
        j.last_error.as_deref(),
        Some("attempts exhausted (3): dependency down")
    );
    let j = until_status(&e.store, permanent, Status::Dead).await;
    assert_eq!(
        (j.attempts, j.last_error.as_deref()),
        (1, Some("simulated permanent failure"))
    );
    let j = until_status(&e.store, unknown, Status::Dead).await;
    assert_eq!(
        j.last_error.as_deref(),
        Some("no handler registered for this kind")
    );

    // Manual retry from the dead letters gets a fresh attempt budget.
    let j = e
        .store
        .retry(always)
        .await
        .expect("retry")
        .expect("was dead");
    assert_eq!((j.status, j.attempts), (Status::Queued, 0));
    let j = until_status(&e.store, always, Status::Dead).await;
    assert_eq!(j.attempts, 3);
    assert!(
        e.store.retry(flaky).await.expect("retry").is_none(),
        "succeeded jobs are not retried"
    );

    let m = w.shutdown().await;
    assert_eq!(m.retried.load(Ordering::Relaxed), 2 + 2 + 2);
    assert_eq!(m.dead.load(Ordering::Relaxed), 4);
}

#[tokio::test]
async fn cancellation_of_queued_running_and_finished_jobs() {
    if skip() {
        return;
    }
    let e = env().await;
    let w = start(&e.store, job_queue::handlers::demo_registry(), fast(2));

    let mut later = new("echo", Value::Null);
    later.run_at = Some(time::OffsetDateTime::now_utc() + time::Duration::hours(1));
    let later = submit(&e.store, later).await;
    assert!(
        matches!(e.store.cancel(later).await.expect("cancel"), CancelOutcome::Cancelled(j) if j.status == Status::Cancelled)
    );

    let long = submit(&e.store, new("sleep", json!({"ms": 60_000}))).await;
    until_status(&e.store, long, Status::Running).await;
    assert!(
        matches!(e.store.cancel(long).await.expect("cancel"), CancelOutcome::Requested(j) if j.cancel_requested)
    );
    let t = Instant::now();
    let j = until_status(&e.store, long, Status::Cancelled).await;
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "noticed at the next heartbeat: {:?}",
        t.elapsed()
    );
    assert!(!j.cancel_requested && j.locked_by.is_none());

    assert!(matches!(
        e.store.cancel(long).await.expect("cancel"),
        CancelOutcome::AlreadyFinished(_)
    ));
    assert!(matches!(
        e.store.cancel(Uuid::new_v4()).await.expect("cancel"),
        CancelOutcome::NotFound
    ));
    let m = w.shutdown().await;
    assert_eq!(m.cancelled.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn crashed_worker_jobs_are_recovered_and_its_late_writes_fenced() {
    if skip() {
        return;
    }
    let e = env().await;
    let retryable = submit(&e.store, new("echo", json!("again"))).await;
    let mut last_try = new("echo", Value::Null);
    last_try.max_attempts = 1;
    let last_try = submit(&e.store, last_try).await;

    // A "ghost" worker claims both and dies: no heartbeat, no result.
    let claimed = e
        .store
        .claim("default", "ghost", 10, Duration::from_secs(1))
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 2);

    let w = start(&e.store, job_queue::handlers::demo_registry(), fast(2));
    let j = until_status(&e.store, retryable, Status::Succeeded).await;
    assert_eq!(j.attempts, 2, "the crashed attempt counts");
    let j = until_status(&e.store, last_try, Status::Dead).await;
    assert!(
        j.last_error
            .as_deref()
            .is_some_and(|m| m.starts_with("lease expired")),
        "{:?}",
        j.last_error
    );

    // The ghost wakes up: its writes are rejected and it owns nothing.
    let lease = |id: Uuid| {
        claimed
            .iter()
            .find(|j| j.id == id)
            .and_then(|j| j.lease_id)
            .expect("lease")
    };
    let (l_retryable, l_last) = (lease(retryable), lease(last_try));
    assert!(
        !e.store
            .complete(retryable, l_retryable, &json!("stale"))
            .await
            .expect("complete")
    );
    assert!(!e.store.bury(last_try, l_last, "late").await.expect("bury"));
    let renewed = e
        .store
        .heartbeat(&[l_retryable, l_last], Duration::from_secs(1))
        .await
        .expect("hb");
    assert!(renewed.is_empty());
    assert_eq!(get(&e.store, retryable).await.result, Some(json!("again")));
    let m = w.shutdown().await;
    assert_eq!(m.reaped.load(Ordering::Relaxed), 2);
}

/// Regression: writes used to be fenced by worker id only, so a stale attempt could overwrite a
/// later claim of the same job by the same worker, and a claim whose response was lost was
/// renewed forever by that worker's heartbeat.
#[tokio::test]
async fn lease_tokens_fence_claims_of_the_same_worker() {
    if skip() {
        return;
    }
    let e = env().await;
    let id = submit(&e.store, new("echo", Value::Null)).await;
    let first = e
        .store
        .claim("default", "w1", 1, Duration::from_millis(300))
        .await
        .expect("claim")
        .remove(0);
    // The worker never learned of this claim, so it never heartbeats it: the lease just expires.
    eventually(
        "first lease to be reaped",
        Duration::from_secs(5),
        || async { !e.store.reap_expired().await.expect("reap").is_empty() },
    )
    .await;
    let second = e
        .store
        .claim("default", "w1", 1, Duration::from_secs(30))
        .await
        .expect("claim")
        .remove(0);
    assert_eq!((second.id, second.attempts), (id, 2));
    let (l1, l2) = (
        first.lease_id.expect("lease"),
        second.lease_id.expect("lease"),
    );
    assert_ne!(l1, l2);
    let renewed = e
        .store
        .heartbeat(&[l1], Duration::from_secs(30))
        .await
        .expect("hb");
    assert!(renewed.is_empty(), "stale lease not renewed");
    let renewed = e
        .store
        .heartbeat(&[l1, l2], Duration::from_secs(30))
        .await
        .expect("hb");
    assert_eq!(renewed, [(l2, false)], "only the current lease is renewed");
    assert!(
        !e.store
            .complete(id, l1, &json!("stale"))
            .await
            .expect("complete"),
        "stale attempt fenced"
    );
    assert!(!e.store.release(id, l1).await.expect("release"));
    assert!(
        e.store
            .complete(id, l2, &json!("current"))
            .await
            .expect("complete")
    );
    assert_eq!(get(&e.store, id).await.result, Some(json!("current")));
}

#[tokio::test]
async fn heartbeats_keep_long_jobs_leased() {
    if skip() {
        return;
    }
    let e = env().await;
    // Two workers, so a reaper other than the owner is running too.
    let a = start(&e.store, job_queue::handlers::demo_registry(), fast(1));
    let b = start(&e.store, job_queue::handlers::demo_registry(), fast(1));
    let id = submit(&e.store, new("sleep", json!({"ms": 3500}))).await; // 3.5 leases
    let j = until_status(&e.store, id, Status::Succeeded).await;
    assert_eq!(j.attempts, 1, "never reaped while its worker was alive");
    let (ma, mb) = (a.shutdown().await, b.shutdown().await);
    assert_eq!(
        ma.reaped.load(Ordering::Relaxed) + mb.reaped.load(Ordering::Relaxed),
        0
    );
}

#[tokio::test]
async fn bounded_concurrency_and_no_duplicates_without_crashes() {
    if skip() {
        return;
    }
    let e = env().await;
    let executions: Arc<Mutex<HashMap<Uuid, u32>>> = Arc::default();
    let global = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0))); // (current, max)
    let mut workers = Vec::new();
    let mut per_worker_max = Vec::new();
    for _ in 0..3 {
        let local = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
        per_worker_max.push(Arc::clone(&local));
        let (executions, global) = (Arc::clone(&executions), Arc::clone(&global));
        let mut reg = Registry::default();
        reg.register("track", move |ctx| {
            let (executions, global, local) = (
                Arc::clone(&executions),
                Arc::clone(&global),
                Arc::clone(&local),
            );
            async move {
                for g in [&*global, &*local] {
                    let now = g.0.fetch_add(1, Ordering::SeqCst) + 1;
                    g.1.fetch_max(now, Ordering::SeqCst);
                }
                *executions.lock().expect("lock").entry(ctx.id).or_default() += 1;
                tokio::time::sleep(Duration::from_millis(15)).await;
                for g in [&*global, &*local] {
                    g.0.fetch_sub(1, Ordering::SeqCst);
                }
                Ok(Value::Null)
            }
        });
        workers.push(start(&e.store, reg, fast(4)));
    }
    let mut ids = Vec::new();
    for _ in 0..120 {
        ids.push(submit(&e.store, new("track", Value::Null)).await);
    }
    let last = Mutex::new(Vec::new());
    let finished = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let counts = e.store.counts().await.expect("counts");
            if counts
                .iter()
                .any(|c| c.status == "succeeded" && c.count == 120)
            {
                break;
            }
            *last.lock().expect("lock") = counts;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    if finished.is_err() {
        let filter = job_queue::store::ListFilter {
            limit: 5,
            status: Some(Status::Running),
            ..Default::default()
        };
        let stuck = e.store.list(&filter).await.expect("list");
        let metrics: Vec<String> = workers.iter().map(|w| w.metrics.render()).collect();
        panic!(
            "not all jobs succeeded: {:?}\nrunning: {stuck:#?}\nmetrics: {metrics:#?}",
            last.lock().expect("lock")
        );
    }
    let executions = executions.lock().expect("lock").clone();
    assert_eq!(executions.len(), 120);
    assert!(
        executions.values().all(|&n| n == 1),
        "a job ran twice without any crash"
    );
    for local in &per_worker_max {
        assert!(
            local.1.load(Ordering::SeqCst) <= 4,
            "per-worker concurrency bound"
        );
    }
    let max = global.1.load(Ordering::SeqCst);
    assert!(
        (5..=12).contains(&max),
        "workers ran in parallel within the global bound: {max}"
    );
    for w in workers {
        w.shutdown().await;
    }
}

#[tokio::test]
async fn graceful_shutdown_finishes_short_jobs_and_releases_long_ones() {
    if skip() {
        return;
    }
    let e = env().await;
    let mut reg = job_queue::handlers::demo_registry(); // `sleep` is cooperative
    reg.register("stubborn", |_| async {
        tokio::time::sleep(Duration::from_secs(30)).await; // ignores cancellation
        Ok(Value::Null)
    });
    let mut cfg = fast(4);
    cfg.shutdown_grace = Duration::from_millis(800);
    let w = start(&e.store, reg, cfg);
    let short = submit(&e.store, new("sleep", json!({"ms": 400}))).await;
    let coop = submit(&e.store, new("sleep", json!({"ms": 30_000}))).await;
    let stubborn = submit(&e.store, new("stubborn", Value::Null)).await;
    for id in [short, coop, stubborn] {
        until_status(&e.store, id, Status::Running).await;
    }
    let t = Instant::now();
    let m = w.shutdown().await;
    let took = t.elapsed();
    assert!(
        took < Duration::from_secs(3),
        "grace 0.8 s + at most 1 s for cancellation: {took:?}"
    );

    assert_eq!(
        get(&e.store, short).await.status,
        Status::Succeeded,
        "finished within the grace period"
    );
    for id in [coop, stubborn] {
        let j = get(&e.store, id).await;
        assert_eq!(
            (j.status, j.attempts, j.locked_by),
            (Status::Queued, 0, None),
            "released without using an attempt"
        );
        assert_eq!(j.last_error.as_deref(), Some("released by worker shutdown"));
    }
    assert_eq!(m.released.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn timeouts_and_panics_are_retryable_failures() {
    if skip() {
        return;
    }
    let e = env().await;
    let mut reg = Registry::default();
    reg.register("stubborn", |_| async {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(Value::Null)
    });
    reg.register("boom", |ctx| async move {
        assert!(ctx.attempt > 100, "simulated handler bug");
        Ok(Value::Null)
    });
    let mut cfg = fast(4);
    cfg.job_timeout = Duration::from_millis(300);
    let w = start(&e.store, reg, cfg);
    let mut slow = new("stubborn", Value::Null);
    slow.max_attempts = 2;
    let slow = submit(&e.store, slow).await;
    let mut boom = new("boom", Value::Null);
    boom.max_attempts = 2;
    let boom = submit(&e.store, boom).await;

    let j = until_status(&e.store, slow, Status::Dead).await;
    assert_eq!(
        j.last_error.as_deref(),
        Some("attempts exhausted (2): timed out after 300ms")
    );
    let j = until_status(&e.store, boom, Status::Dead).await;
    assert_eq!(
        j.last_error.as_deref(),
        Some("attempts exhausted (2): handler panicked")
    );
    let m = w.shutdown().await;
    assert_eq!(
        (
            m.timeouts.load(Ordering::Relaxed),
            m.panics.load(Ordering::Relaxed)
        ),
        (2, 2)
    );
}

#[tokio::test]
async fn priority_order_and_scheduled_start() {
    if skip() {
        return;
    }
    let e = env().await;
    let order: Arc<Mutex<Vec<(String, Instant)>>> = Arc::default();
    let mut reg = Registry::default();
    let o = Arc::clone(&order);
    reg.register("record", move |ctx| {
        let o = Arc::clone(&o);
        async move {
            let name = ctx.payload.as_str().unwrap_or_default().to_owned();
            o.lock().expect("lock").push((name, Instant::now()));
            Ok(Value::Null)
        }
    });
    let t0 = Instant::now();
    for (name, priority, delay) in [
        ("low", -5, None),
        ("high", 10, None),
        ("mid", 0, None),
        ("scheduled", 100, Some(1500)),
    ] {
        let mut j = new("record", json!(name));
        j.priority = priority;
        j.run_at =
            delay.map(|ms| time::OffsetDateTime::now_utc() + time::Duration::milliseconds(ms));
        submit(&e.store, j).await;
    }
    let w = start(&e.store, reg, fast(1)); // one slot: claims follow priority strictly
    eventually("all four to run", Duration::from_secs(10), || async {
        order.lock().expect("lock").len() == 4
    })
    .await;
    let order = order.lock().expect("lock").clone();
    let names: Vec<&str> = order.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["high", "mid", "low", "scheduled"]);
    // Small tolerance: run_at uses the database clock, `t0` the test's.
    assert!(
        order[3].1 >= t0 + Duration::from_millis(1400),
        "scheduled job started early"
    );
    w.shutdown().await;
}
