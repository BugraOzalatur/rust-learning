//! Passwords, session tokens and the `AuthUser` extractor.
//!
//! - Passwords: Argon2id with the crate's defaults (m = 19 MiB, t = 2, p = 1), PHC string format.
//!   Hashing is CPU- and memory-heavy, so it runs on the blocking pool behind a semaphore.
//! - Sessions: 32 random bytes from the OS (`tsk_` + hex), returned once. Only their SHA-256 is
//!   stored, so a database leak yields no working tokens. Tokens are opaque and revocable
//!   (logout deletes the row), which JWTs aren't without extra machinery.

use crate::AppState;
use crate::error::ApiError;
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, Salt, SaltString};
use aws_lc_rs::digest;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use std::sync::Arc;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Role of a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Regular user.
    User,
    /// Administrator.
    Admin,
}

impl Role {
    /// Database representation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Admin => "admin",
        }
    }

    fn parse(s: &str) -> Self {
        if s == "admin" {
            Self::Admin
        } else {
            Self::User
        }
    }
}

/// The authenticated caller, extracted from `Authorization: Bearer <token>`.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    /// User id.
    pub id: Uuid,
    /// Role.
    pub role: Role,
}

impl AuthUser {
    /// `Forbidden` unless the caller is an admin.
    ///
    /// # Errors
    /// [`ApiError::Forbidden`].
    pub fn require_admin(&self) -> Result<(), ApiError> {
        if self.role == Role::Admin {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of a token, hex-encoded: the database key for a session.
#[must_use]
pub fn token_hash(token: &str) -> String {
    hex(digest::digest(&digest::SHA256, token.as_bytes()).as_ref())
}

/// A new random session token.
///
/// # Errors
/// The OS random source failed (should not happen on supported systems).
pub fn new_token() -> Result<String, ApiError> {
    let mut buf = [0u8; 32];
    SystemRandom::new()
        .fill(&mut buf)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("OS random source failed")))?;
    Ok(format!("tsk_{}", hex(&buf)))
}

/// Password hashing with bounded concurrency.
#[derive(Debug, Clone)]
pub struct Passwords {
    permits: Arc<Semaphore>,
    /// Hash of a random password, verified when the user doesn't exist so that "unknown email"
    /// and "wrong password" take the same time (no user enumeration through timing).
    dummy_hash: Arc<str>,
}

// ANCHOR: argon2
fn hash_blocking(password: &str) -> Result<String, ApiError> {
    let mut salt = [0u8; Salt::RECOMMENDED_LENGTH];
    SystemRandom::new()
        .fill(&mut salt)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("OS random source failed")))?;
    let salt = SaltString::encode_b64(&salt)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("salt: {e}")))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("hash: {e}")))
}

fn verify_blocking(password: &str, phc: &str) -> bool {
    PasswordHash::new(phc).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}
// ANCHOR_END: argon2

impl Passwords {
    /// Prepares the dummy hash (one Argon2 run).
    ///
    /// # Errors
    /// Hashing failed.
    pub async fn new(concurrency: usize) -> Result<Self, ApiError> {
        let dummy = new_token()?;
        let dummy_hash = tokio::task::spawn_blocking(move || hash_blocking(&dummy))
            .await
            .map_err(|e| ApiError::Internal(e.into()))??;
        Ok(Self {
            permits: Arc::new(Semaphore::new(concurrency.max(1))),
            dummy_hash: dummy_hash.into(),
        })
    }

    /// Hashes a password on the blocking pool.
    ///
    /// # Errors
    /// Hashing failed or the semaphore closed.
    pub async fn hash(&self, password: String) -> Result<String, ApiError> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| ApiError::Unavailable)?;
        tokio::task::spawn_blocking(move || hash_blocking(&password))
            .await
            .map_err(|e| ApiError::Internal(e.into()))?
    }

    /// Verifies a password; with `None` it checks against the dummy hash and returns false.
    ///
    /// # Errors
    /// The semaphore closed or the blocking task panicked.
    // ANCHOR: dummy_verify
    pub async fn verify(&self, password: String, phc: Option<String>) -> Result<bool, ApiError> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| ApiError::Unavailable)?;
        let known = phc.is_some();
        let phc = phc.unwrap_or_else(|| self.dummy_hash.to_string());
        let ok = tokio::task::spawn_blocking(move || verify_blocking(&password, &phc))
            .await
            .map_err(|e| ApiError::Internal(e.into()))?;
        Ok(known && ok)
    }
    // ANCHOR_END: dummy_verify
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|t| t.starts_with("tsk_") && t.len() == 68)
            .ok_or(ApiError::Unauthorized)?;
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT u.id, u.role FROM sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(token_hash(token))
        .fetch_optional(&state.pool)
        .await?;
        let (id, role) = row.ok_or(ApiError::Unauthorized)?;
        Ok(Self {
            id,
            role: Role::parse(&role),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_hashed() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 68);
        assert_eq!(token_hash(&a).len(), 64);
        assert_ne!(token_hash(&a), token_hash(&b));
        // SHA-256("abc"), FIPS 180-2 test vector.
        assert_eq!(
            token_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn password_round_trip() {
        let h = hash_blocking("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_blocking("correct horse battery", &h));
        assert!(!verify_blocking("wrong", &h));
        assert!(!verify_blocking("x", "not a phc string"));
    }
}
