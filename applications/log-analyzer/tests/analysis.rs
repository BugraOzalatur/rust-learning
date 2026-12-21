//! End-to-end analysis, merge associativity, and CLI.
use log_analyzer::Stats;
use proptest::prelude::*;
use std::process::Command;

fn line(ip: &str, path: &str, status: u16, secs: &str) -> String {
    format!(
        r#"{ip} - - [10/Oct/2024:13:{:02}:00 +0000] "GET {path}?q=1 HTTP/1.1" {status} 100 "-" "test" {secs}"#,
        status % 60
    )
}

fn sample() -> String {
    let mut s = String::new();
    for i in 0..90 {
        s.push_str(&line("10.0.0.1", "/", 200, &format!("0.{:03}", i + 1)));
        s.push('\n');
    }
    for _ in 0..10 {
        s.push_str(&line("10.0.0.2", "/api", 503, "1.5"));
        s.push('\n');
    }
    s.push_str("not a log line\n");
    s
}

#[test]
fn summary_numbers() {
    let s = Stats::read(sample().as_bytes()).unwrap().summary(3);
    assert_eq!((s.requests, s.malformed, s.bytes), (100, 1, 10_000));
    assert_eq!(s.first_malformed_lines, [101]);
    assert_eq!(s.status_classes[1].1, 90);
    assert!((s.server_error_rate - 0.10).abs() < 1e-12);
    assert_eq!(
        s.top_paths[0],
        ("/".to_string(), 90),
        "query strings stripped"
    );
    assert_eq!(s.top_error_paths, [("/api".to_string(), 10)]);
    let [p50, _, p99] = s.latency_p50_p95_p99_us.unwrap();
    assert!((50_000..=56_000).contains(&p50), "{p50}");
    assert!((1_500_000..=1_700_000).contains(&p99), "{p99}");
}

#[test]
fn invalid_utf8_line_is_malformed_not_fatal() {
    let mut bytes = sample().into_bytes();
    bytes.extend_from_slice(b"\xff\xfe\n");
    let s = Stats::read(&bytes[..]).unwrap().summary(1);
    assert_eq!(s.malformed, 2);
}

proptest! {
    #[test]
    fn split_and_merge_equals_whole(split in 0usize..102) {
        let text = sample();
        let lines: Vec<&str> = text.lines().collect();
        let (a, b) = lines.split_at(split.min(lines.len()));
        let whole = Stats::read(text.as_bytes()).unwrap().summary(5);
        let left = Stats::read(a.join("\n").as_bytes()).unwrap();
        let right = Stats::read(b.join("\n").as_bytes()).unwrap();
        let merged = left.merge(&right).summary(5);
        // Line numbers differ per input; everything else must match.
        prop_assert_eq!(merged.requests, whole.requests);
        prop_assert_eq!(merged.malformed, whole.malformed);
        prop_assert_eq!(merged.top_paths, whole.top_paths);
        prop_assert_eq!(merged.latency_p50_p95_p99_us, whole.latency_p50_p95_p99_us);
    }
}

#[test]
fn cli_parallel_files() {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..4)
        .map(|i| {
            let p = dir.path().join(format!("{i}.log"));
            std::fs::write(&p, sample()).unwrap();
            p
        })
        .collect();
    let out = Command::new(env!("CARGO_BIN_EXE_logan"))
        .args(&paths)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["requests"], 400);
    assert_eq!(v["malformed"], 4);
}
