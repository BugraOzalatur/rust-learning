//! Log output as a collector sees it: JSON lines with span context, filtered, without secrets.
use error_handling::Redacted;
use serde_json::Value;
use std::io::Write;
use std::sync::{Arc, Mutex};
use telemetry::logging::{self, LogFormat};

/// An in-memory `MakeWriter`.
#[derive(Clone, Default)]
struct Buf(Arc<Mutex<Vec<u8>>>);

impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buf {
    type Writer = Buf;
    fn make_writer(&'a self) -> Buf {
        self.clone()
    }
}

fn capture(format: LogFormat, filter: &str, f: impl FnOnce()) -> String {
    let buf = Buf::default();
    let sub = logging::subscriber(format, filter, buf.clone()).expect("subscriber");
    tracing::subscriber::with_default(sub, f);
    let bytes = buf.0.lock().expect("lock").clone();
    String::from_utf8(bytes).expect("utf-8")
}

#[test]
fn json_lines_carry_span_fields_and_never_the_secret() {
    let out = capture(LogFormat::Json, "info", || {
        let password = Redacted::new("hunter2".to_owned());
        let span = tracing::info_span!("request", request_id = "r-42", method = "POST");
        let _g = span.enter();
        tracing::info!(user = "ada", ?password, "login attempt");
        tracing::debug!("filtered out at info level");
    });
    let lines: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).expect("one JSON object per line"))
        .collect();
    assert_eq!(lines.len(), 1, "{out}");
    let l = &lines[0];
    assert_eq!(l["level"], "INFO");
    assert_eq!(l["message"], "login attempt");
    assert_eq!(
        l["user"], "ada",
        "event fields are flattened to the top level"
    );
    assert_eq!(l["password"], "[REDACTED]");
    assert_eq!(
        l["span"]["request_id"], "r-42",
        "span context on every line"
    );
    assert!(!out.contains("hunter2"));
}

#[test]
fn per_target_directives_and_bad_input() {
    let out = capture(LogFormat::Pretty, "warn,noisy=error,app=debug", || {
        tracing::warn!(target: "noisy", "suppressed");
        tracing::debug!(target: "app", "kept");
        tracing::info!(target: "other", "suppressed");
    });
    assert!(out.contains("kept") && !out.contains("suppressed"), "{out}");
    assert!(matches!(
        logging::subscriber(LogFormat::Json, "info,=[", Buf::default()),
        Err(logging::Error::Filter(_))
    ));
    assert!(matches!(
        "xml".parse::<LogFormat>(),
        Err(logging::Error::Format(_))
    ));
}
