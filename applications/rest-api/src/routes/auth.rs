//! Registration, login, logout and `/v1/me`.

use super::{body, rfc3339};
use crate::AppState;
use crate::auth::{AuthUser, new_token, token_hash};
use crate::error::{ApiError, Validator};
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Credentials {
    email: String,
    password: String,
}

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct UserRow {
    id: Uuid,
    email: String,
    role: String,
    created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct User {
    id: Uuid,
    email: String,
    role: String,
    created_at: String,
}

impl From<UserRow> for User {
    fn from(r: UserRow) -> Self {
        Self {
            id: r.id,
            email: r.email,
            role: r.role,
            created_at: rfc3339(r.created_at),
        }
    }
}

/// Minimal structural check; the real proof of an address is a confirmation email (not built).
pub(crate) fn valid_email(e: &str) -> bool {
    let Some((local, domain)) = e.split_once('@') else {
        return false;
    };
    e.len() <= 254
        && !local.is_empty()
        && local.len() <= 64
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !e.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub(crate) async fn register(
    State(s): State<AppState>,
    req: Result<Json<Credentials>, JsonRejection>,
) -> Result<(StatusCode, Json<User>), ApiError> {
    let req = body(req)?;
    let email = req.email.trim();
    let mut v = Validator::default();
    v.check(
        !valid_email(email),
        "email",
        "must be a valid email address",
    );
    let len = req.password.chars().count();
    v.check(
        !(12..=128).contains(&len),
        "password",
        "must be 12-128 characters",
    );
    v.finish()?;
    let hash = s.passwords.hash(req.password).await?;
    let row = sqlx::query_as::<_, UserRow>("INSERT INTO users (id, email, password_hash) VALUES ($1, $2, $3) RETURNING id, email, role, created_at")
        .bind(Uuid::new_v4())
        .bind(email)
        .bind(hash)
        .fetch_one(&s.pool)
        .await;
    match row {
        Ok(r) => Ok((StatusCode::CREATED, Json(r.into()))),
        // Revealing that an address is registered is inherent to unique sign-up; rate limiting
        // bounds how fast it can be probed (see SECURITY.md).
        Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            Err(ApiError::Conflict("email is already registered"))
        }
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct LoginResponse {
    token: String,
    expires_at: String,
}

pub(crate) async fn login(
    State(s): State<AppState>,
    req: Result<Json<Credentials>, JsonRejection>,
) -> Result<Json<LoginResponse>, ApiError> {
    let req = body(req)?;
    if req.password.chars().count() > 128 {
        return Err(ApiError::Unauthorized);
    }
    let user: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE lower(email) = lower($1)")
            .bind(req.email.trim())
            .fetch_optional(&s.pool)
            .await?;
    let (id, phc) = user.map_or((None, None), |(id, h)| (Some(id), Some(h)));
    // Always runs one Argon2 verification, so unknown emails and wrong passwords take the same time.
    if !s.passwords.verify(req.password, phc).await? {
        return Err(ApiError::Unauthorized);
    }
    let id = id.ok_or(ApiError::Unauthorized)?;
    let token = new_token()?;
    let expires_at = OffsetDateTime::now_utc() + s.session_ttl;
    let mut tx = s.pool.begin().await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND expires_at < now()")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)")
        .bind(token_hash(&token))
        .bind(id)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(LoginResponse {
        token,
        expires_at: rfc3339(expires_at),
    }))
}

pub(crate) async fn logout(
    State(s): State<AppState>,
    _user: AuthUser,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    // `AuthUser` already validated the header; read the token again to revoke exactly this session.
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(ApiError::Unauthorized)?;
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token_hash(token))
        .execute(&s.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn me(State(s): State<AppState>, user: AuthUser) -> Result<Json<User>, ApiError> {
    let row: UserRow =
        sqlx::query_as("SELECT id, email, role, created_at FROM users WHERE id = $1")
            .bind(user.id)
            .fetch_one(&s.pool)
            .await?;
    Ok(Json(row.into()))
}

#[cfg(test)]
mod tests {
    use super::valid_email;

    #[test]
    fn email_shapes() {
        for ok in ["a@example.com", "first.last+tag@sub.example.org"] {
            assert!(valid_email(ok), "{ok}");
        }
        for bad in [
            "",
            "plain",
            "@example.com",
            "a@",
            "a@b",
            "a@.com",
            "a@com.",
            "a b@example.com",
            "a@b@c.com",
        ] {
            assert!(!valid_email(bad), "{bad}");
        }
    }
}
