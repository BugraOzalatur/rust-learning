//! `/v1/admin/*`: role-based authorization example.

use super::auth::{User, UserRow};
use super::query;
use crate::AppState;
use crate::auth::AuthUser;
use crate::error::{ApiError, Validator};
use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UsersQuery {
    limit: Option<u32>,
    offset: Option<u32>,
}

/// Admin-only user listing (offset pagination is fine for a small, admin-only table).
pub(crate) async fn users(
    State(s): State<AppState>,
    user: AuthUser,
    q: Result<Query<UsersQuery>, QueryRejection>,
) -> Result<Json<Vec<User>>, ApiError> {
    user.require_admin()?;
    let q = query(q)?;
    let (limit, offset) = (q.limit.unwrap_or(50), q.offset.unwrap_or(0));
    let mut v = Validator::default();
    v.check(
        !(1..=200).contains(&limit),
        "limit",
        "must be between 1 and 200",
    );
    v.check(offset > 100_000, "offset", "must be at most 100000");
    v.finish()?;
    let rows: Vec<UserRow> = sqlx::query_as(
        "SELECT id, email, role, created_at FROM users ORDER BY created_at, id LIMIT $1 OFFSET $2",
    )
    .bind(i64::from(limit))
    .bind(i64::from(offset))
    .fetch_all(&s.pool)
    .await?;
    Ok(Json(rows.into_iter().map(User::from).collect()))
}
