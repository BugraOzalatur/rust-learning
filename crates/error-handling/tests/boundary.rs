//! Integration test: a typed library error, an application boundary and an HTTP-like response.

use error_handling::{AppError, ErrorKind, ResultExt, display_chain};

/// A library-style error: precise, typed, no knowledge of HTTP.
#[derive(Debug, thiserror::Error)]
enum RepoError {
    #[error("row {0} not found")]
    Missing(u64),
    #[error("connection lost")]
    Connection(#[source] std::io::Error),
}

fn repo_get(id: u64) -> Result<String, RepoError> {
    match id {
        1 => Ok("alice".to_owned()),
        2 => Err(RepoError::Connection(std::io::Error::other(
            "reset by peer",
        ))),
        _ => Err(RepoError::Missing(id)),
    }
}

/// The boundary maps each library variant to an application kind exactly once.
fn handler(id: u64) -> Result<String, AppError> {
    repo_get(id).map_err(|e| match e {
        RepoError::Missing(_) => {
            AppError::new(ErrorKind::NotFound, "user not found").with_source(e)
        }
        RepoError::Connection(_) => AppError::from_kind(ErrorKind::Unavailable).with_source(e),
    })
}

fn respond(id: u64) -> (u16, String) {
    match handler(id) {
        Ok(body) => (200, body),
        Err(e) => (e.http_status(), e.public_message().to_owned()),
    }
}

#[test]
fn maps_library_errors_to_responses() {
    assert_eq!(respond(1), (200, "alice".to_owned()));
    assert_eq!(respond(7), (404, "user not found".to_owned()));
    assert_eq!(
        respond(2),
        (503, "the service is temporarily unavailable".to_owned())
    );
}

#[test]
fn logs_get_the_full_chain_clients_do_not() {
    let err = handler(2).unwrap_err();
    let log_line = display_chain(&err);
    assert!(log_line.contains("reset by peer"));
    assert!(!err.public_message().contains("reset by peer"));
}

#[test]
fn interoperates_with_anyhow() {
    // anyhow::Error doesn't implement std::error::Error, but it converts into a boxed error.
    fn step() -> anyhow::Result<()> {
        anyhow::bail!("config key `port` missing")
    }
    let err = step()
        .map_err(Into::<Box<dyn std::error::Error + Send + Sync>>::into)
        .with_kind(ErrorKind::Validation, "invalid configuration")
        .unwrap_err();
    assert_eq!(err.http_status(), 400);
    assert!(display_chain(&err).contains("port"));
}
