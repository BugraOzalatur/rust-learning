//! Runs the `cfg` binary with a controlled environment.
use std::process::{Command, Output};

fn cfg(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_cfg"));
    c.env_clear().args(args);
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().expect("binary runs")
}

#[test]
fn show_check_get() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("app.toml");
    std::fs::write(&f, "[server]\nport = 9000\n").unwrap();
    let f = f.to_str().unwrap();
    let out = cfg(&["-c", f, "show"], &[("APP_LOG__LEVEL", "warn")]);
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("server.port = 9000  # file"), "{s}");
    assert!(
        s.contains("log.level = \"warn\"  # env APP_LOG__LEVEL"),
        "{s}"
    );
    assert!(s.contains("database.url = \"<redacted>\""), "{s}");

    assert_eq!(
        String::from_utf8_lossy(&cfg(&["-s", "server.port=1", "get", "server.port"], &[]).stdout),
        "1\n"
    );
    let secret = cfg(&["get", "database.url"], &[]);
    assert!(!secret.status.success());
    assert_eq!(
        String::from_utf8_lossy(&cfg(&["get", "database.url", "--reveal"], &[]).stdout),
        "sqlite://app.db\n"
    );
}

#[test]
fn invalid_config_exits_78_with_all_errors() {
    let out = cfg(
        &["-s", "server.port=0", "check"],
        &[("APP_SERVER__TIMEOUT", "5")],
    );
    assert_eq!(out.status.code(), Some(78));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("unknown key `server.timeout`")
            && err.contains("did you mean `server.timeout_secs`"),
        "{err}"
    );
}
