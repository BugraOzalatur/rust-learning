//! Demonstration handlers used by the `jobs worker` binary. Real deployments register their own
//! (`Registry::register`); these show the contract: idempotent effects, cooperative cancellation,
//! permanent vs retryable errors, and CPU work off the async threads.

use crate::job::JobError;
use crate::worker::{JobContext, Registry};
use serde_json::{Value, json};
use std::time::Duration;

fn field_u64(p: &Value, name: &str, default: u64, max: u64) -> Result<u64, JobError> {
    match p.get(name) {
        None => Ok(default),
        Some(v) => v.as_u64().filter(|n| *n <= max).ok_or_else(|| {
            JobError::Permanent(format!("`{name}` must be an integer in 0..={max}"))
        }),
    }
}

/// `echo`: returns its payload.
async fn echo(ctx: JobContext) -> Result<Value, JobError> {
    Ok(ctx.payload)
}

/// `sleep {"ms": n}`: waits, stopping early when cancelled.
async fn sleep(ctx: JobContext) -> Result<Value, JobError> {
    let ms = field_u64(&ctx.payload, "ms", 1000, 3_600_000)?;
    tokio::select! {
        () = tokio::time::sleep(Duration::from_millis(ms)) => Ok(json!({"slept_ms": ms})),
        () = ctx.cancel.cancelled() => Err(JobError::Retryable("cancelled".into())),
    }
}

/// `flaky {"fail_times": n}`: fails (retryably) on the first n attempts.
async fn flaky(ctx: JobContext) -> Result<Value, JobError> {
    let n = field_u64(&ctx.payload, "fail_times", 1, 100)?;
    if u64::try_from(ctx.attempt).unwrap_or(0) <= n {
        return Err(JobError::Retryable(format!(
            "simulated failure on attempt {}",
            ctx.attempt
        )));
    }
    Ok(json!({"succeeded_on_attempt": ctx.attempt}))
}

/// `fail`: fails permanently.
async fn fail(_ctx: JobContext) -> Result<Value, JobError> {
    Err(JobError::Permanent("simulated permanent failure".into()))
}

/// `sha256 {"data": "...", "rounds": n}`: iterated hashing on the blocking pool.
async fn sha256(ctx: JobContext) -> Result<Value, JobError> {
    let rounds = field_u64(&ctx.payload, "rounds", 1, 10_000_000)?;
    let data = ctx
        .payload
        .get("data")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .as_bytes()
        .to_vec();
    let cancel = ctx.cancel.clone();
    let digest = tokio::task::spawn_blocking(move || {
        let mut d = data;
        for i in 0..rounds {
            if i % 10_000 == 0 && cancel.is_cancelled() {
                return None;
            }
            d = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &d)
                .as_ref()
                .to_vec();
        }
        Some(d.iter().map(|b| format!("{b:02x}")).collect::<String>())
    })
    .await
    .map_err(|e| JobError::Retryable(format!("hashing task failed: {e}")))?
    .ok_or_else(|| JobError::Retryable("cancelled".into()))?;
    Ok(json!({"rounds": rounds, "sha256": digest}))
}

/// Registry with `echo`, `sleep`, `flaky`, `fail` and `sha256`.
#[must_use]
pub fn demo_registry() -> Registry {
    let mut r = Registry::default();
    r.register("echo", echo)
        .register("sleep", sleep)
        .register("flaky", flaky)
        .register("fail", fail)
        .register("sha256", sha256);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    fn ctx(payload: Value, attempt: i32) -> JobContext {
        JobContext {
            id: uuid::Uuid::new_v4(),
            kind: "t".into(),
            payload,
            attempt,
            cancel: CancellationToken::new(),
        }
    }

    #[tokio::test]
    async fn demo_handlers_follow_their_contracts() {
        assert_eq!(echo(ctx(json!({"a": 1}), 1)).await, Ok(json!({"a": 1})));
        assert!(matches!(
            flaky(ctx(json!({"fail_times": 2}), 2)).await,
            Err(JobError::Retryable(_))
        ));
        assert_eq!(
            flaky(ctx(json!({"fail_times": 2}), 3)).await,
            Ok(json!({"succeeded_on_attempt": 3}))
        );
        assert!(matches!(
            fail(ctx(Value::Null, 1)).await,
            Err(JobError::Permanent(_))
        ));
        assert!(matches!(
            sleep(ctx(json!({"ms": "x"}), 1)).await,
            Err(JobError::Permanent(_))
        ));
        // SHA-256("abc"), FIPS 180-2 test vector.
        let r = sha256(ctx(json!({"data": "abc"}), 1)).await.expect("hash");
        assert_eq!(
            r["sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sleep_stops_when_cancelled() {
        let c = ctx(json!({"ms": 60_000}), 1);
        let token = c.cancel.clone();
        let h = tokio::spawn(sleep(c));
        tokio::time::sleep(Duration::from_millis(10)).await;
        token.cancel();
        assert!(matches!(
            h.await.expect("join"),
            Err(JobError::Retryable(_))
        ));
    }
}
