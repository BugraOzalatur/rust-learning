//! The job record and the values that describe one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

/// Lifecycle state. A retry waiting for its backoff is `Queued` with a future `run_at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Waiting for `run_at` and a free worker.
    Queued,
    /// Claimed by a worker that holds an unexpired lease.
    Running,
    /// Finished successfully.
    Succeeded,
    /// Cancelled before or while running.
    Cancelled,
    /// Dead letter: permanent failure, attempts exhausted, or no handler.
    Dead,
}

impl Status {
    /// Every status, in lifecycle order.
    pub const ALL: [Self; 5] = [
        Self::Queued,
        Self::Running,
        Self::Succeeded,
        Self::Cancelled,
        Self::Dead,
    ];

    /// The database spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Cancelled => "cancelled",
            Self::Dead => "dead",
        }
    }

    /// Parses the database spelling.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s)
    }

    /// True once the job will not run again without a manual retry.
    #[must_use]
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Cancelled | Self::Dead)
    }
}

/// A status string the database should never contain (its CHECK constraint forbids it).
#[derive(Debug, thiserror::Error)]
#[error("unknown job status {0:?}")]
pub struct UnknownStatus(String);

impl TryFrom<String> for Status {
    type Error = UnknownStatus;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s).ok_or(UnknownStatus(s))
    }
}

/// A stored job.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Job {
    /// Identifier.
    pub id: Uuid,
    /// Queue name; workers subscribe to queues.
    pub queue: String,
    /// Selects the handler.
    pub kind: String,
    /// Handler input.
    pub payload: Value,
    /// Lifecycle state.
    #[sqlx(try_from = "String")]
    pub status: Status,
    /// Higher runs first among ready jobs of the same queue.
    pub priority: i16,
    /// Claims so far (a claim that ended in a graceful release is given back).
    pub attempts: i32,
    /// Claims allowed before the job becomes a dead letter.
    pub max_attempts: i32,
    /// Earliest start.
    #[serde(with = "time::serde::rfc3339")]
    pub run_at: OffsetDateTime,
    /// Caller-supplied deduplication key, unique per queue.
    pub idempotency_key: Option<String>,
    /// Worker holding the lease while running.
    pub locked_by: Option<String>,
    /// Lease expiry while running.
    #[serde(with = "time::serde::rfc3339::option")]
    pub lease_until: Option<OffsetDateTime>,
    /// Fencing token of the current claim (internal; not serialized).
    #[serde(skip)]
    pub lease_id: Option<Uuid>,
    /// Cancellation was requested while running; the worker is told at its next heartbeat.
    pub cancel_requested: bool,
    /// Most recent failure.
    pub last_error: Option<String>,
    /// Handler output on success.
    pub result: Option<Value>,
    /// Submission time.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Last change.
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// When it reached a finished status.
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// Default for [`NewJob::max_attempts`].
pub const DEFAULT_MAX_ATTEMPTS: i32 = 5;

/// A job to submit.
#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    /// Queue name (`[a-z0-9_-]{1,64}`).
    pub queue: String,
    /// Handler name (`[a-z0-9_.-]{1,64}`).
    pub kind: String,
    /// Handler input.
    pub payload: Value,
    /// −100..=100.
    pub priority: i16,
    /// 1..=100.
    pub max_attempts: i32,
    /// Earliest start; `None` means now.
    pub run_at: Option<OffsetDateTime>,
    /// Deduplication key (1..=200 bytes).
    pub idempotency_key: Option<String>,
}

impl NewJob {
    /// A job with default priority, attempts and start time.
    #[must_use]
    pub fn new(queue: &str, kind: &str, payload: Value) -> Self {
        Self {
            queue: queue.to_owned(),
            kind: kind.to_owned(),
            payload,
            priority: 0,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            run_at: None,
            idempotency_key: None,
        }
    }

    /// Every problem with the fields, as `(field, message)`. Mirrors the table's CHECK constraints.
    #[must_use]
    pub fn problems(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        if !valid_name(&self.queue, false) {
            out.push(("queue", "must match [a-z0-9_-]{1,64}"));
        }
        if !valid_name(&self.kind, true) {
            out.push(("kind", "must match [a-z0-9_.-]{1,64}"));
        }
        if !(-100..=100).contains(&self.priority) {
            out.push(("priority", "must be between -100 and 100"));
        }
        if !(1..=100).contains(&self.max_attempts) {
            out.push(("max_attempts", "must be between 1 and 100"));
        }
        if let Some(k) = &self.idempotency_key
            && !(1..=200).contains(&k.len())
        {
            out.push(("idempotency_key", "must be 1-200 bytes"));
        }
        out
    }
}

/// Queue (`allow_dot = false`) and kind (`true`) names: lowercase ASCII, digits, `_`, `-`.
#[must_use]
pub fn valid_name(s: &str, allow_dot: bool) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b == b'_'
                || b == b'-'
                || (allow_dot && b == b'.')
        })
}

/// How a handler failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobError {
    /// Worth retrying (timeouts, 5xx, contention): retried with backoff until attempts run out.
    #[error("{0}")]
    Retryable(String),
    /// Retrying can't help (invalid payload, 4xx): straight to the dead letters.
    #[error("{0}")]
    Permanent(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trips_and_rejects_unknown() {
        for s in Status::ALL {
            assert_eq!(Status::try_from(s.as_str().to_owned()).ok(), Some(s));
        }
        assert!(Status::try_from("failed".to_owned()).is_err());
        assert!(Status::Dead.is_finished() && !Status::Running.is_finished());
    }

    #[test]
    fn validation_mirrors_the_check_constraints() {
        assert!(
            NewJob::new("emails", "send.welcome", Value::Null)
                .problems()
                .is_empty()
        );
        let mut j = NewJob::new("Emails", "a b", Value::Null);
        j.priority = 101;
        j.max_attempts = 0;
        j.idempotency_key = Some(String::new());
        let fields: Vec<_> = j.problems().into_iter().map(|(f, _)| f).collect();
        assert_eq!(
            fields,
            [
                "queue",
                "kind",
                "priority",
                "max_attempts",
                "idempotency_key"
            ]
        );
        assert!(!valid_name("a.b", false) && valid_name("a.b", true));
        assert!(!valid_name(&"a".repeat(65), true));
    }
}
