//! All SQL. Every worker write is *fenced* by the claim's `lease_id`: it applies only while the
//! row is still `running` under that same claim, so an attempt whose lease was taken back (by the
//! reaper, even if the same worker claimed the job again) cannot overwrite the current one.

use crate::job::{Job, NewJob, Status};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

const COLUMNS: &str = "id, queue, kind, payload, status, priority, attempts, max_attempts, run_at, \
    idempotency_key, locked_by, lease_until, lease_id, cancel_requested, last_error, result, created_at, \
    updated_at, finished_at";

const RELEASE: &str = "UPDATE jobs SET status = 'queued', attempts = GREATEST(attempts - 1, 0), run_at = now(),
    last_error = 'released by worker shutdown', updated_at = now(), locked_by = NULL, lease_until = NULL, lease_id = NULL";

/// Longest stored error message, in bytes.
pub const MAX_ERROR_LEN: usize = 2000;

/// Store failures.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The idempotency key exists with a different queue, kind or payload.
    #[error("idempotency key reused with a different request")]
    IdempotencyConflict(Box<Job>),
    /// Database error.
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

/// Result of [`Store::submit`].
#[derive(Debug)]
pub enum Submitted {
    /// A new job.
    Created(Job),
    /// The job previously submitted with the same idempotency key and request.
    Existing(Job),
}

/// Result of [`Store::cancel`].
#[derive(Debug)]
pub enum CancelOutcome {
    /// It was queued and is now cancelled.
    Cancelled(Job),
    /// It is running; its worker cancels it at the next heartbeat.
    Requested(Job),
    /// It had already finished.
    AlreadyFinished(Job),
    /// No such job.
    NotFound,
}

/// Filters for [`Store::list`]; newest first.
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    /// Only this queue.
    pub queue: Option<String>,
    /// Only this status.
    pub status: Option<Status>,
    /// Rows strictly older than this `(created_at, id)` position.
    pub before: Option<(OffsetDateTime, Uuid)>,
    /// Page size.
    pub limit: i64,
}

/// Jobs per `(queue, status)`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, sqlx::FromRow)]
pub struct QueueCount {
    /// Queue.
    pub queue: String,
    /// Status.
    pub status: String,
    /// Number of jobs.
    pub count: i64,
}

/// A job whose lease the reaper took back.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Reaped {
    /// Job.
    pub id: Uuid,
    /// The worker that lost it.
    pub worker: String,
    /// New status: `queued` (retry) or `dead` (attempts exhausted).
    #[sqlx(try_from = "String")]
    pub status: Status,
}

/// Cheap to clone (wraps the pool).
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
}

fn secs(d: Duration) -> f64 {
    d.as_secs_f64()
}

/// Truncates on a character boundary.
fn clip(s: &str) -> &str {
    if s.len() <= MAX_ERROR_LEN {
        return s;
    }
    let mut end = MAX_ERROR_LEN;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

impl Store {
    /// Wraps a pool.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Connects with a bounded pool and acquire timeout.
    ///
    /// # Errors
    /// Connection failures.
    pub async fn connect(
        url: &str,
        max_connections: u32,
        acquire_timeout: Duration,
    ) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(acquire_timeout)
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    /// The pool.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Inserts a job, or returns the existing one for a repeated idempotency key.
    ///
    /// # Errors
    /// [`StoreError::IdempotencyConflict`] if the key was used for a different request.
    pub async fn submit(&self, job: &NewJob) -> Result<Submitted, StoreError> {
        let sql = format!(
            "INSERT INTO jobs (id, queue, kind, payload, priority, max_attempts, run_at, idempotency_key)
             VALUES ($1, $2, $3, $4, $5, $6, COALESCE($7, now()), $8)
             ON CONFLICT (queue, idempotency_key) WHERE idempotency_key IS NOT NULL DO NOTHING
             RETURNING {COLUMNS}"
        );
        let inserted: Option<Job> = sqlx::query_as(&sql)
            .bind(Uuid::new_v4())
            .bind(&job.queue)
            .bind(&job.kind)
            .bind(&job.payload)
            .bind(job.priority)
            .bind(job.max_attempts)
            .bind(job.run_at)
            .bind(&job.idempotency_key)
            .fetch_optional(&self.pool)
            .await?;
        if let Some(j) = inserted {
            return Ok(Submitted::Created(j));
        }
        // DO NOTHING waited for any concurrent insert of the key to commit, so the row is visible.
        let sql = format!("SELECT {COLUMNS} FROM jobs WHERE queue = $1 AND idempotency_key = $2");
        let existing: Job = sqlx::query_as(&sql)
            .bind(&job.queue)
            .bind(&job.idempotency_key)
            .fetch_one(&self.pool)
            .await?;
        if existing.kind == job.kind && existing.payload == job.payload {
            Ok(Submitted::Existing(existing))
        } else {
            Err(StoreError::IdempotencyConflict(Box::new(existing)))
        }
    }

    /// One job.
    ///
    /// # Errors
    /// Database errors.
    pub async fn get(&self, id: Uuid) -> Result<Option<Job>, sqlx::Error> {
        let sql = format!("SELECT {COLUMNS} FROM jobs WHERE id = $1");
        sqlx::query_as(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// A page of jobs, newest first.
    ///
    /// # Errors
    /// Database errors.
    pub async fn list(&self, f: &ListFilter) -> Result<Vec<Job>, sqlx::Error> {
        let sql = format!(
            "SELECT {COLUMNS} FROM jobs
             WHERE ($1::text IS NULL OR queue = $1)
               AND ($2::text IS NULL OR status = $2)
               AND ($3::timestamptz IS NULL OR (created_at, id) < ($3, $4))
             ORDER BY created_at DESC, id DESC
             LIMIT $5"
        );
        let (before_at, before_id) = f.before.unzip();
        sqlx::query_as(&sql)
            .bind(&f.queue)
            .bind(f.status.map(Status::as_str))
            .bind(before_at)
            .bind(before_id)
            .bind(f.limit)
            .fetch_all(&self.pool)
            .await
    }

    /// Cancels a queued job now, or flags a running one for its worker.
    ///
    /// # Errors
    /// Database errors.
    pub async fn cancel(&self, id: Uuid) -> Result<CancelOutcome, sqlx::Error> {
        // SET expressions see the old row: `status` on the right is the pre-update value.
        let sql = format!(
            "UPDATE jobs SET
                 status = CASE WHEN status = 'queued' THEN 'cancelled' ELSE status END,
                 cancel_requested = (status = 'running'),
                 finished_at = CASE WHEN status = 'queued' THEN now() ELSE finished_at END,
                 last_error = CASE WHEN status = 'queued' THEN 'cancelled' ELSE last_error END,
                 updated_at = now()
             WHERE id = $1 AND status IN ('queued', 'running')
             RETURNING {COLUMNS}"
        );
        let updated: Option<Job> = sqlx::query_as(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(match updated {
            Some(j) if j.status == Status::Cancelled => CancelOutcome::Cancelled(j),
            Some(j) => CancelOutcome::Requested(j),
            None => match self.get(id).await? {
                Some(j) => CancelOutcome::AlreadyFinished(j),
                None => CancelOutcome::NotFound,
            },
        })
    }

    /// Requeues a dead or cancelled job with a fresh attempt budget. `None` if it isn't in one of
    /// those states (or doesn't exist).
    ///
    /// # Errors
    /// Database errors.
    pub async fn retry(&self, id: Uuid) -> Result<Option<Job>, sqlx::Error> {
        let sql = format!(
            "UPDATE jobs SET status = 'queued', attempts = 0, run_at = now(), cancel_requested = false,
                 result = NULL, finished_at = NULL, updated_at = now()
             WHERE id = $1 AND status IN ('dead', 'cancelled')
             RETURNING {COLUMNS}"
        );
        sqlx::query_as(&sql)
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Deletes a finished job. `None` if it doesn't exist, `Some(false)` if it isn't finished.
    ///
    /// # Errors
    /// Database errors.
    pub async fn delete_finished(&self, id: Uuid) -> Result<Option<bool>, sqlx::Error> {
        let deleted = sqlx::query(
            "DELETE FROM jobs WHERE id = $1 AND status IN ('succeeded', 'cancelled', 'dead')",
        )
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        if deleted == 1 {
            return Ok(Some(true));
        }
        Ok(self.get(id).await?.map(|_| false))
    }

    /// Job counts per queue and status.
    ///
    /// # Errors
    /// Database errors.
    pub async fn counts(&self) -> Result<Vec<QueueCount>, sqlx::Error> {
        sqlx::query_as("SELECT queue, status, count(*) AS count FROM jobs GROUP BY queue, status ORDER BY queue, status")
            .fetch_all(&self.pool)
            .await
    }

    /// Per queue: seconds since the oldest ready job became ready (queueing latency).
    ///
    /// # Errors
    /// Database errors.
    pub async fn oldest_ready_age(&self) -> Result<Vec<(String, f64)>, sqlx::Error> {
        sqlx::query_as(
            "SELECT queue, EXTRACT(EPOCH FROM now() - min(run_at))::float8
             FROM jobs WHERE status = 'queued' AND run_at <= now() GROUP BY queue ORDER BY queue",
        )
        .fetch_all(&self.pool)
        .await
    }

    // ---- worker side ----------------------------------------------------------------------

    /// Claims up to `n` ready jobs of `queue`: marks them running, counts the attempt, and leases
    /// them to `worker`. `SKIP LOCKED` lets concurrent workers claim disjoint rows without waiting.
    ///
    /// # Errors
    /// Database errors.
    pub async fn claim(
        &self,
        queue: &str,
        worker: &str,
        n: usize,
        lease: Duration,
    ) -> Result<Vec<Job>, sqlx::Error> {
        let sql = format!(
            "WITH next AS (
                 SELECT id FROM jobs
                 WHERE queue = $1 AND status = 'queued' AND run_at <= now()
                 ORDER BY priority DESC, run_at, id
                 LIMIT $3
                 FOR UPDATE SKIP LOCKED)
             UPDATE jobs SET status = 'running', attempts = attempts + 1, locked_by = $2,
                 lease_id = gen_random_uuid(), lease_until = now() + make_interval(secs => $4), updated_at = now()
             FROM next WHERE jobs.id = next.id
             RETURNING {}",
            COLUMNS
                .split(", ")
                .map(|c| format!("jobs.{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut jobs: Vec<Job> = sqlx::query_as(&sql)
            .bind(queue)
            .bind(worker)
            .bind(i64::try_from(n).unwrap_or(i64::MAX))
            .bind(secs(lease))
            .fetch_all(&self.pool)
            .await?;
        // RETURNING order is unspecified.
        jobs.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.run_at.cmp(&b.run_at)));
        Ok(jobs)
    }

    /// Extends the given leases. Returns `(lease_id, cancel_requested)` for each one still held: a
    /// lease missing from the result was taken back by the reaper. Only leases the worker is
    /// actually running are renewed, so a claim whose response was lost expires and is reaped.
    ///
    /// # Errors
    /// Database errors.
    pub async fn heartbeat(
        &self,
        leases: &[Uuid],
        lease: Duration,
    ) -> Result<Vec<(Uuid, bool)>, sqlx::Error> {
        if leases.is_empty() {
            return Ok(Vec::new());
        }
        sqlx::query_as(
            "UPDATE jobs SET lease_until = now() + make_interval(secs => $2)
             WHERE lease_id = ANY($1) AND status = 'running'
             RETURNING lease_id, cancel_requested",
        )
        .bind(leases)
        .bind(secs(lease))
        .fetch_all(&self.pool)
        .await
    }

    /// Records success. `false` if `worker` no longer owns the job (fenced).
    ///
    /// # Errors
    /// Database errors.
    pub async fn complete(
        &self,
        id: Uuid,
        lease: Uuid,
        result: &Value,
    ) -> Result<bool, sqlx::Error> {
        let n = sqlx::query(
            "UPDATE jobs SET status = 'succeeded', result = $3, finished_at = now(), updated_at = now(),
                 locked_by = NULL, lease_until = NULL, lease_id = NULL, cancel_requested = false
             WHERE id = $1 AND lease_id = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(lease)
        .bind(result)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Schedules another attempt after `delay`. `false` if fenced.
    ///
    /// # Errors
    /// Database errors.
    pub async fn retry_later(
        &self,
        id: Uuid,
        lease: Uuid,
        error: &str,
        delay: Duration,
    ) -> Result<bool, sqlx::Error> {
        let n = sqlx::query(
            "UPDATE jobs SET status = 'queued', last_error = $3, run_at = now() + make_interval(secs => $4),
                 updated_at = now(), locked_by = NULL, lease_until = NULL, lease_id = NULL
             WHERE id = $1 AND lease_id = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(lease)
        .bind(clip(error))
        .bind(secs(delay))
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Moves the job to the dead letters. `false` if fenced.
    ///
    /// # Errors
    /// Database errors.
    pub async fn bury(&self, id: Uuid, lease: Uuid, error: &str) -> Result<bool, sqlx::Error> {
        self.finish(Status::Dead, id, lease, error).await
    }

    /// Marks the job cancelled. `false` if fenced.
    ///
    /// # Errors
    /// Database errors.
    pub async fn mark_cancelled(&self, id: Uuid, lease: Uuid) -> Result<bool, sqlx::Error> {
        self.finish(Status::Cancelled, id, lease, "cancelled").await
    }

    async fn finish(
        &self,
        status: Status,
        id: Uuid,
        lease: Uuid,
        error: &str,
    ) -> Result<bool, sqlx::Error> {
        let n = sqlx::query(
            "UPDATE jobs SET status = $3, last_error = $4, finished_at = now(), updated_at = now(),
                 locked_by = NULL, lease_until = NULL, lease_id = NULL, cancel_requested = false
             WHERE id = $1 AND lease_id = $2 AND status = 'running'",
        )
        .bind(id)
        .bind(lease)
        .bind(status.as_str())
        .bind(clip(error))
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Gives one claim back (graceful shutdown) without consuming its attempt. `false` if fenced.
    ///
    /// # Errors
    /// Database errors.
    pub async fn release(&self, id: Uuid, lease: Uuid) -> Result<bool, sqlx::Error> {
        let n = sqlx::query(&format!(
            "{RELEASE} WHERE id = $1 AND lease_id = $2 AND status = 'running'"
        ))
        .bind(id)
        .bind(lease)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    /// Gives back everything `worker` still holds (the last step of its shutdown).
    ///
    /// # Errors
    /// Database errors.
    pub async fn release_all(&self, worker: &str) -> Result<u64, sqlx::Error> {
        Ok(sqlx::query(&format!(
            "{RELEASE} WHERE locked_by = $1 AND status = 'running'"
        ))
        .bind(worker)
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    /// Takes back expired leases (crashed or stalled workers): requeue if attempts remain, else
    /// dead-letter. Safe to run from every worker at once (row locks serialize them).
    ///
    /// # Errors
    /// Database errors.
    pub async fn reap_expired(&self) -> Result<Vec<Reaped>, sqlx::Error> {
        sqlx::query_as(
            "WITH expired AS (
                 SELECT id, locked_by FROM jobs
                 WHERE status = 'running' AND lease_until < now()
                 FOR UPDATE SKIP LOCKED)
             UPDATE jobs SET
                 status = CASE WHEN jobs.attempts >= jobs.max_attempts THEN 'dead' ELSE 'queued' END,
                 finished_at = CASE WHEN jobs.attempts >= jobs.max_attempts THEN now() END,
                 last_error = 'lease expired: worker crashed, stalled or lost its database connection',
                 run_at = now(), updated_at = now(), locked_by = NULL, lease_until = NULL, lease_id = NULL, cancel_requested = false
             FROM expired WHERE jobs.id = expired.id
             RETURNING jobs.id, expired.locked_by AS worker, jobs.status",
        )
        .fetch_all(&self.pool)
        .await
    }

    /// Deletes up to `batch` succeeded or cancelled jobs finished more than `age` ago. Dead
    /// letters are kept until someone retries or deletes them.
    ///
    /// # Errors
    /// Database errors.
    pub async fn purge_finished(&self, age: Duration, batch: i64) -> Result<u64, sqlx::Error> {
        Ok(sqlx::query(
            "DELETE FROM jobs WHERE id IN (
                 SELECT id FROM jobs
                 WHERE status IN ('succeeded', 'cancelled') AND finished_at < now() - make_interval(secs => $1)
                 LIMIT $2)",
        )
        .bind(secs(age))
        .bind(batch)
        .execute(&self.pool)
        .await?
        .rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_respects_char_boundaries() {
        let s = "é".repeat(MAX_ERROR_LEN); // 2 bytes each
        let c = clip(&s);
        assert!(c.len() <= MAX_ERROR_LEN && c.chars().all(|ch| ch == 'é'));
        assert_eq!(clip("short"), "short");
    }
}
