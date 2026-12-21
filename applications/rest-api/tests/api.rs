//! End-to-end tests: the real router on a real socket, against PostgreSQL 17 in Docker
//! (testcontainers). Set `SKIP_DOCKER_TESTS=1` to skip explicitly on machines without Docker.

use reqwest::StatusCode;
use rest_api::config::{Config, Secret};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt};

struct App {
    base: String,
    http: reqwest::Client,
    pool: sqlx::PgPool,
    ready: Arc<AtomicBool>,
    pg: ContainerAsync<Postgres>,
}

fn skip() -> bool {
    let skip = std::env::var("SKIP_DOCKER_TESTS").is_ok_and(|v| v == "1");
    if skip {
        eprintln!("SKIP_DOCKER_TESTS=1: skipping a Docker-backed test");
    }
    skip
}

async fn app_with(tweak: impl FnOnce(&mut Config)) -> App {
    let pg = Postgres::default()
        .with_tag("17-alpine")
        .start()
        .await
        .expect("start postgres (is Docker running? set SKIP_DOCKER_TESTS=1 to skip)");
    let url = format!(
        "postgres://postgres:postgres@{}:{}/postgres",
        pg.get_host().await.expect("host"),
        pg.get_host_port_ipv4(5432).await.expect("port")
    );
    let mut cfg = Config {
        database_url: Secret::new(url),
        bind: "127.0.0.1:0".parse().expect("addr"),
        db_max_connections: 5,
        db_acquire_timeout_secs: 2,
        request_timeout_secs: 5,
        session_ttl_hours: 24,
        trust_forwarded_for: false,
        rate_limit_per_sec: 1000,
        auth_rate_limit_per_min: 1000,
        password_hash_concurrency: 4,
        run_migrations: true,
        shutdown_grace_secs: 1,
    };
    tweak(&mut cfg);
    let state = rest_api::build_state(&cfg).await.expect("state");
    let (pool, ready) = (state.pool.clone(), Arc::clone(&state.ready));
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
    App {
        base,
        http,
        pool,
        ready,
        pg,
    }
}

async fn app() -> App {
    app_with(|_| {}).await
}

impl App {
    async fn send(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = self.http.request(
            method.parse().expect("method"),
            format!("{}{path}", self.base),
        );
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.expect("send");
        let status = resp.status();
        let text = resp.text().await.expect("body");
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn user(&self, email: &str) -> String {
        let creds = json!({"email": email, "password": "correct horse battery"});
        let (s, _) = self
            .send("POST", "/v1/auth/register", None, Some(creds.clone()))
            .await;
        assert_eq!(s, StatusCode::CREATED);
        let (s, v) = self.send("POST", "/v1/auth/login", None, Some(creds)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v["token"].as_str().expect("token").to_owned()
    }
}

#[test]
fn openapi_documents_exactly_the_routes() {
    let spec: Value = serde_json::from_str(rest_api::OPENAPI).expect("valid JSON");
    assert_eq!(spec["openapi"], "3.1.0");
    let mut documented = BTreeSet::new();
    for (path, item) in spec["paths"].as_object().expect("paths") {
        for method in item
            .as_object()
            .expect("path item")
            .keys()
            .filter(|k| *k != "parameters")
        {
            documented.insert((method.to_uppercase(), path.clone()));
        }
    }
    let routed: BTreeSet<_> = rest_api::ROUTES
        .iter()
        .map(|(m, p)| ((*m).to_owned(), (*p).to_owned()))
        .collect();
    assert_eq!(documented, routed);
}

#[tokio::test]
async fn auth_flow() {
    if skip() {
        return;
    }
    let a = app().await;
    let creds = json!({"email": "Ada@Example.com", "password": "correct horse battery"});
    let (s, v) = a.send("POST", "/v1/auth/register", None, Some(creds)).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        (v["email"].as_str(), v["role"].as_str()),
        (Some("Ada@Example.com"), Some("user"))
    );
    assert!(
        v.get("password_hash").is_none(),
        "hash never leaves the server"
    );
    let (s, v) = a
        .send(
            "POST",
            "/v1/auth/register",
            None,
            Some(json!({"email": "ada@example.COM", "password": "another long password"})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "emails are case-insensitive"
    );
    let (s, v) = a
        .send(
            "POST",
            "/v1/auth/register",
            None,
            Some(json!({"email": "nope", "password": "short"})),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let fields: Vec<&str> = v["error"]["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .map(|f| f["field"].as_str().expect("name"))
        .collect();
    assert_eq!(
        fields,
        ["email", "password"],
        "all problems reported at once"
    );

    for bad in [
        json!({"email": "ada@example.com", "password": "wrong password!!"}),
        json!({"email": "ghost@example.com", "password": "correct horse battery"}),
    ] {
        let resp = a
            .http
            .post(format!("{}/v1/auth/login", a.base))
            .json(&bad)
            .send()
            .await
            .expect("send");
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(resp.headers()["www-authenticate"], "Bearer");
    }
    let (s, v) = a
        .send(
            "POST",
            "/v1/auth/login",
            None,
            Some(json!({"email": "ada@example.com", "password": "correct horse battery"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let token = v["token"].as_str().expect("token").to_owned();
    assert!(token.starts_with("tsk_") && token.len() == 68);
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_one(&a.pool)
        .await
        .expect("row");
    assert_ne!(stored, token, "only the hash is stored");

    assert_eq!(
        a.send("GET", "/v1/me", Some(&token), None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        a.send("GET", "/v1/me", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        a.send(
            "GET",
            "/v1/me",
            Some(&format!("tsk_{}", "0".repeat(64))),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        a.send("POST", "/v1/auth/logout", Some(&token), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        a.send("GET", "/v1/me", Some(&token), None).await.0,
        StatusCode::UNAUTHORIZED,
        "revoked"
    );

    // Expired sessions are rejected.
    let t2 = {
        let (_, v) = a
            .send(
                "POST",
                "/v1/auth/login",
                None,
                Some(json!({"email": "ada@example.com", "password": "correct horse battery"})),
            )
            .await;
        v["token"].as_str().expect("token").to_owned()
    };
    sqlx::query("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .execute(&a.pool)
        .await
        .expect("expire");
    assert_eq!(
        a.send("GET", "/v1/me", Some(&t2), None).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn tasks_crud_ownership_and_optimistic_locking() {
    if skip() {
        return;
    }
    let a = app().await;
    let alice = a.user("alice@example.com").await;
    let bob = a.user("bob@example.com").await;
    let (s, t) = a
        .send(
            "POST",
            "/v1/tasks",
            Some(&alice),
            Some(json!({"title": "  Write report ", "due_date": "2027-01-15"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(
        (
            t["title"].as_str(),
            t["status"].as_str(),
            t["version"].as_i64(),
            t["due_date"].as_str()
        ),
        (
            Some("Write report"),
            Some("todo"),
            Some(1),
            Some("2027-01-15")
        )
    );
    let id = t["id"].as_str().expect("id").to_owned();
    let path = format!("/v1/tasks/{id}");

    for (m, body) in [
        ("GET", None),
        ("PATCH", Some(json!({"status": "done"}))),
        ("DELETE", None),
    ] {
        assert_eq!(
            a.send(m, &path, Some(&bob), body).await.0,
            StatusCode::NOT_FOUND,
            "{m}: other users' tasks look absent"
        );
    }
    let (s, t) = a
        .send(
            "PATCH",
            &path,
            Some(&alice),
            Some(json!({"status": "doing", "expected_version": 1})),
        )
        .await;
    assert_eq!(
        (s, t["version"].as_i64(), t["title"].as_str()),
        (StatusCode::OK, Some(2), Some("Write report")),
        "untouched fields kept"
    );
    let (s, v) = a
        .send(
            "PATCH",
            &path,
            Some(&alice),
            Some(json!({"title": "Stale edit", "expected_version": 1})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "lost update prevented"
    );
    let (s, t) = a
        .send(
            "PATCH",
            &path,
            Some(&alice),
            Some(json!({"due_date": null})),
        )
        .await;
    assert_eq!(
        (s, t["due_date"].is_null()),
        (StatusCode::OK, true),
        "null clears"
    );
    let (s, v) = a
        .send(
            "PATCH",
            &path,
            Some(&alice),
            Some(json!({"status": "archived", "title": ""})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["fields"].as_array().map(Vec::len)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some(2))
    );
    assert_eq!(
        a.send("DELETE", &path, Some(&alice), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        a.send("GET", &path, Some(&alice), None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        a.send("GET", "/v1/tasks/not-a-uuid", Some(&alice), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn pagination_filtering_and_literal_search() {
    if skip() {
        return;
    }
    let a = app().await;
    let u = a.user("pager@example.com").await;
    for i in 0..25 {
        let title = match i {
            3 => "50% off_sale".to_owned(),
            4 => "500 offers".to_owned(),
            _ => format!("task {i:02}"),
        };
        let due = if i < 5 {
            json!("2027-01-01")
        } else {
            json!(null)
        };
        let (s, _) = a
            .send(
                "POST",
                "/v1/tasks",
                Some(&u),
                Some(json!({"title": title, "due_date": due})),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED);
    }
    // Walk all pages: no duplicates, nothing missing, newest first.
    let (mut seen, mut cursor, mut pages) = (Vec::new(), None::<String>, 0);
    loop {
        let path = match &cursor {
            Some(c) => format!("/v1/tasks?limit=10&cursor={c}"),
            None => "/v1/tasks?limit=10".to_owned(),
        };
        let (s, v) = a.send("GET", &path, Some(&u), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        pages += 1;
        seen.extend(v["items"].as_array().expect("items").iter().map(|t| {
            t["created_at"].as_str().expect("ts").to_owned() + t["id"].as_str().expect("id")
        }));
        match v["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    assert_eq!((pages, seen.len()), (3, 25));
    let unique: BTreeSet<_> = seen.iter().collect();
    assert_eq!(unique.len(), 25);
    let mut sorted = seen.clone();
    sorted.sort_by(|x, y| y.cmp(x));
    assert_eq!(seen, sorted, "descending by (created_at, id)");

    let (_, v) = a
        .send("GET", "/v1/tasks?q=50%25%20off", Some(&u), None)
        .await; // q = "50% off"
    let titles: Vec<&str> = v["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|t| t["title"].as_str().expect("t"))
        .collect();
    assert_eq!(
        titles,
        ["50% off_sale"],
        "% is literal, not a wildcard (\"500 offers\" must not match)"
    );
    let (_, v) = a
        .send("GET", "/v1/tasks?q=%27%20OR%201%3D1%20--", Some(&u), None)
        .await;
    assert_eq!(
        v["items"].as_array().map(Vec::len),
        Some(0),
        "SQL in a parameter is just text"
    );
    let (_, v) = a
        .send(
            "GET",
            "/v1/tasks?due_before=2027-01-02&limit=100",
            Some(&u),
            None,
        )
        .await;
    assert_eq!(v["items"].as_array().map(Vec::len), Some(5));
    let (_, v) = a.send("GET", "/v1/tasks?status=done", Some(&u), None).await;
    assert_eq!(v["items"].as_array().map(Vec::len), Some(0));
    for (q, code) in [
        ("limit=0", StatusCode::UNPROCESSABLE_ENTITY),
        ("limit=101", StatusCode::UNPROCESSABLE_ENTITY),
        ("cursor=garbage", StatusCode::UNPROCESSABLE_ENTITY),
        ("status=nope", StatusCode::UNPROCESSABLE_ENTITY),
        ("sort=title", StatusCode::BAD_REQUEST),
        ("limit=abc", StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            a.send("GET", &format!("/v1/tasks?{q}"), Some(&u), None)
                .await
                .0,
            code,
            "{q}"
        );
    }
}

#[tokio::test]
async fn malformed_input_errors_and_request_ids() {
    if skip() {
        return;
    }
    let a = app().await;
    let u = a.user("errors@example.com").await;
    let resp = a
        .http
        .post(format!("{}/v1/tasks", a.base))
        .bearer_auth(&u)
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .expect("send");
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert!(
        resp.headers().get("x-request-id").is_some(),
        "generated request id returned"
    );
    let v: Value = resp.json().await.expect("json");
    assert_eq!(v["error"]["code"], "invalid_body");
    let (s, _) = a
        .send(
            "POST",
            "/v1/tasks",
            Some(&u),
            Some(json!({"title": "x", "owner_id": "00000000-0000-0000-0000-000000000000"})),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::BAD_REQUEST,
        "unknown fields rejected (no mass assignment)"
    );
    let big = "x".repeat(70 * 1024);
    let (s, _) = a
        .send(
            "POST",
            "/v1/tasks",
            Some(&u),
            Some(json!({"title": "t", "description": big})),
        )
        .await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    let (s, v) = a.send("GET", "/nope", None, None).await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::NOT_FOUND, Some("not_found"))
    );
    let resp = a
        .http
        .get(format!("{}/health/live", a.base))
        .header("x-request-id", "trace-abc-123")
        .send()
        .await
        .expect("send");
    assert_eq!(
        resp.headers()["x-request-id"],
        "trace-abc-123",
        "incoming id propagated"
    );
}

#[tokio::test]
async fn admin_endpoints_require_the_admin_role() {
    if skip() {
        return;
    }
    let a = app().await;
    let t = a.user("root@example.com").await;
    let (s, v) = a.send("GET", "/v1/admin/users", Some(&t), None).await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("forbidden"))
    );
    rest_api::promote(&a.pool, "ROOT@example.com")
        .await
        .expect("promote");
    let (s, v) = a.send("GET", "/v1/admin/users", Some(&t), None).await;
    assert_eq!((s, v.as_array().map(Vec::len)), (StatusCode::OK, Some(1)));
    assert!(
        rest_api::promote(&a.pool, "missing@example.com")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn auth_endpoints_are_rate_limited() {
    if skip() {
        return;
    }
    let a = app_with(|c| c.auth_rate_limit_per_min = 3).await;
    let bad = json!({"email": "x@example.com", "password": "wrong password!!"});
    for _ in 0..3 {
        assert_eq!(
            a.send("POST", "/v1/auth/login", None, Some(bad.clone()))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
    }
    let resp = a
        .http
        .post(format!("{}/v1/auth/login", a.base))
        .json(&bad)
        .send()
        .await
        .expect("send");
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    let retry: u64 = resp.headers()["retry-after"]
        .to_str()
        .expect("ascii")
        .parse()
        .expect("seconds");
    assert!(
        (1..=20).contains(&retry),
        "3/min refills one attempt every 20 s: {retry}"
    );
    for _ in 0..10 {
        assert_eq!(
            a.send("GET", "/health/live", None, None).await.0,
            StatusCode::OK,
            "probes are not limited"
        );
    }
}

#[tokio::test]
async fn readiness_follows_shutdown_and_database() {
    if skip() {
        return;
    }
    let a = app().await;
    assert_eq!(
        a.send("GET", "/health/ready", None, None).await.0,
        StatusCode::OK
    );
    a.ready.store(false, Ordering::Relaxed);
    assert_eq!(
        a.send("GET", "/health/ready", None, None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    a.ready.store(true, Ordering::Relaxed);
    a.pg.stop().await.expect("stop postgres");
    let started = std::time::Instant::now();
    assert_eq!(
        a.send("GET", "/health/ready", None, None).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "readiness answers quickly when the DB is gone"
    );
    assert_eq!(
        a.send("GET", "/health/live", None, None).await.0,
        StatusCode::OK,
        "liveness ignores the database"
    );
}
