//! `/v1/tasks`: CRUD with ownership checks, filtering, keyset pagination and optimistic locking.

use super::{body, query, rfc3339};
use crate::AppState;
use crate::auth::AuthUser;
use crate::error::{ApiError, Validator};
use axum::Json;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize};
use time::macros::format_description;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

const STATUSES: [&str; 3] = ["todo", "doing", "done"];
const DATE: &[time::format_description::FormatItem<'static>] =
    format_description!("[year]-[month]-[day]");

#[derive(Debug, sqlx::FromRow)]
struct TaskRow {
    id: Uuid,
    title: String,
    description: String,
    status: String,
    due_date: Option<Date>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// A task as returned by the API.
#[derive(Debug, Serialize)]
pub(crate) struct Task {
    id: Uuid,
    title: String,
    description: String,
    status: String,
    due_date: Option<String>,
    version: i32,
    created_at: String,
    updated_at: String,
}

impl From<TaskRow> for Task {
    fn from(r: TaskRow) -> Self {
        Self {
            id: r.id,
            title: r.title,
            description: r.description,
            status: r.status,
            due_date: r.due_date.and_then(|d| d.format(DATE).ok()),
            version: r.version,
            created_at: rfc3339(r.created_at),
            updated_at: rfc3339(r.updated_at),
        }
    }
}

const COLUMNS: &str = "id, title, description, status, due_date, version, created_at, updated_at";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateTask {
    title: String,
    #[serde(default)]
    description: String,
    due_date: Option<String>,
}

/// Distinguishes "absent" (`None`) from `null` (`Some(None)`).
fn double_option<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UpdateTask {
    title: Option<String>,
    description: Option<String>,
    status: Option<String>,
    /// `null` clears the due date.
    #[serde(default, deserialize_with = "double_option")]
    due_date: Option<Option<String>>,
    /// If set, the update only applies when the stored version matches (409 otherwise).
    expected_version: Option<i32>,
}

fn parse_date(v: &mut Validator, field: &'static str, s: &str) -> Option<Date> {
    let d = Date::parse(s, DATE).ok();
    v.check(d.is_none(), field, "must be a date in YYYY-MM-DD format");
    d
}

fn check_title(v: &mut Validator, t: &str) {
    v.check(
        t.trim().is_empty() || t.chars().count() > 200,
        "title",
        "must be 1-200 characters and not blank",
    );
}

fn check_description(v: &mut Validator, d: &str) {
    v.check(
        d.chars().count() > 5000,
        "description",
        "must be at most 5000 characters",
    );
}

pub(crate) async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    req: Result<Json<CreateTask>, JsonRejection>,
) -> Result<(StatusCode, Json<Task>), ApiError> {
    let req = body(req)?;
    let mut v = Validator::default();
    check_title(&mut v, &req.title);
    check_description(&mut v, &req.description);
    let due = req
        .due_date
        .as_deref()
        .and_then(|d| parse_date(&mut v, "due_date", d));
    v.finish()?;
    let row: TaskRow = sqlx::query_as(&format!(
        "INSERT INTO tasks (id, owner_id, title, description, due_date) VALUES ($1, $2, $3, $4, $5) RETURNING {COLUMNS}"
    ))
    .bind(Uuid::new_v4())
    .bind(user.id)
    .bind(req.title.trim())
    .bind(&req.description)
    .bind(due)
    .fetch_one(&s.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

pub(crate) async fn get_one(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Task>, ApiError> {
    // Ownership is part of the WHERE clause: another user's task is indistinguishable from a
    // missing one (404, not 403), so ids can't be probed.
    let row: TaskRow = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM tasks WHERE id = $1 AND owner_id = $2"
    ))
    .bind(id)
    .bind(user.id)
    .fetch_optional(&s.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(Json(row.into()))
}

pub(crate) async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    req: Result<Json<UpdateTask>, JsonRejection>,
) -> Result<Json<Task>, ApiError> {
    let req = body(req)?;
    let mut v = Validator::default();
    if let Some(t) = &req.title {
        check_title(&mut v, t);
    }
    if let Some(d) = &req.description {
        check_description(&mut v, d);
    }
    if let Some(st) = &req.status {
        v.check(
            !STATUSES.contains(&st.as_str()),
            "status",
            "must be one of todo, doing, done",
        );
    }
    let (set_due, due) = match &req.due_date {
        None => (false, None),
        Some(None) => (true, None),
        Some(Some(d)) => (true, parse_date(&mut v, "due_date", d)),
    };
    v.finish()?;
    let row: Option<TaskRow> = sqlx::query_as(&format!(
        "UPDATE tasks SET title = COALESCE($3, title), description = COALESCE($4, description), \
         status = COALESCE($5, status), due_date = CASE WHEN $6 THEN $7 ELSE due_date END, \
         version = version + 1, updated_at = now() \
         WHERE id = $1 AND owner_id = $2 AND ($8::int IS NULL OR version = $8) RETURNING {COLUMNS}"
    ))
    .bind(id)
    .bind(user.id)
    .bind(req.title.as_deref().map(str::trim))
    .bind(req.description.as_deref())
    .bind(req.status.as_deref())
    .bind(set_due)
    .bind(due)
    .bind(req.expected_version)
    .fetch_optional(&s.pool)
    .await?;
    if let Some(row) = row {
        return Ok(Json(row.into()));
    }
    // Nothing updated: either it doesn't exist (for this user) or the version moved on.
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT version FROM tasks WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(user.id)
            .fetch_optional(&s.pool)
            .await?;
    Err(if exists.is_some() {
        ApiError::Conflict("task was modified by another request; reload and retry")
    } else {
        ApiError::NotFound
    })
}

pub(crate) async fn delete(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let done = sqlx::query("DELETE FROM tasks WHERE id = $1 AND owner_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&s.pool)
        .await?;
    if done.rows_affected() == 0 {
        Err(ApiError::NotFound)
    } else {
        Ok(StatusCode::NO_CONTENT)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListQuery {
    status: Option<String>,
    /// Case-insensitive substring of the title.
    q: Option<String>,
    due_before: Option<String>,
    limit: Option<u32>,
    cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Page {
    items: Vec<Task>,
    /// Pass as `cursor` to get the next page; absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

/// Cursor = `<created_at in µs>.<id>` of the last item. Opaque to clients; tampering only moves
/// the position within the caller's own tasks (the owner filter still applies).
fn encode_cursor(t: OffsetDateTime, id: Uuid) -> String {
    format!("{}.{id}", t.unix_timestamp_nanos() / 1000)
}

fn decode_cursor(s: &str) -> Option<(OffsetDateTime, Uuid)> {
    let (micros, id) = s.split_once('.')?;
    let micros: i64 = micros.parse().ok()?;
    let t = OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros) * 1000).ok()?;
    Some((t, id.parse().ok()?))
}

/// Escapes `%`, `_` and `\` for `LIKE ... ESCAPE '\'`, so user input is matched literally.
fn like_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 2);
    out.push('%');
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

pub(crate) async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    q: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Json<Page>, ApiError> {
    let q = query(q)?;
    let mut v = Validator::default();
    let limit = q.limit.unwrap_or(20);
    v.check(
        !(1..=100).contains(&limit),
        "limit",
        "must be between 1 and 100",
    );
    if let Some(st) = &q.status {
        v.check(
            !STATUSES.contains(&st.as_str()),
            "status",
            "must be one of todo, doing, done",
        );
    }
    if let Some(text) = &q.q {
        v.check(
            text.chars().count() > 100,
            "q",
            "must be at most 100 characters",
        );
    }
    let due_before = q
        .due_before
        .as_deref()
        .and_then(|d| parse_date(&mut v, "due_before", d));
    let cursor = q.cursor.as_deref().map(decode_cursor);
    v.check(
        matches!(cursor, Some(None)),
        "cursor",
        "is not a valid cursor",
    );
    v.finish()?;
    let (after_t, after_id) = cursor.flatten().unzip();
    let mut rows: Vec<TaskRow> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM tasks WHERE owner_id = $1 \
         AND ($2::text IS NULL OR status = $2) \
         AND ($3::text IS NULL OR title ILIKE $3 ESCAPE '\\') \
         AND ($4::date IS NULL OR due_date < $4) \
         AND ($5::timestamptz IS NULL OR (created_at, id) < ($5, $6)) \
         ORDER BY created_at DESC, id DESC LIMIT $7"
    ))
    .bind(user.id)
    .bind(q.status.as_deref())
    .bind(q.q.as_deref().map(like_pattern))
    .bind(due_before)
    .bind(after_t)
    .bind(after_id)
    .bind(i64::from(limit) + 1) // one extra row tells us whether another page exists
    .fetch_all(&s.pool)
    .await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next_cursor = if more {
        rows.last().map(|r| encode_cursor(r.created_at, r.id))
    } else {
        None
    };
    Ok(Json(Page {
        items: rows.into_iter().map(Task::from).collect(),
        next_cursor,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trip_and_rejects_garbage() {
        let t = OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_123_456_000).unwrap();
        let id = Uuid::new_v4();
        assert_eq!(decode_cursor(&encode_cursor(t, id)), Some((t, id)));
        for bad in [
            "",
            "abc",
            "1.notauuid",
            "x.00000000-0000-0000-0000-000000000000",
        ] {
            assert_eq!(decode_cursor(bad), None, "{bad}");
        }
    }

    #[test]
    fn like_patterns_are_literal() {
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }
}
