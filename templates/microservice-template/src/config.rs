//! Typed configuration, read once at startup from environment variables.
//! Invalid configuration fails fast with a message naming the variable.

use std::net::SocketAddr;
use std::time::Duration;

/// Service configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// `APP_ADDR`, default `0.0.0.0:8080` (all interfaces: inside a container).
    pub addr: SocketAddr,
    /// `APP_SHUTDOWN_GRACE_SECS`, default 20. Keep below the orchestrator's kill timeout.
    pub shutdown_grace: Duration,
    /// `APP_REQUEST_TIMEOUT_SECS`, default 10.
    pub request_timeout: Duration,
    /// `APP_SERVICE_NAME`, default `my-service`. Reported by `/health`.
    pub service_name: String,
}

/// A configuration problem.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {var}={value:?}: {reason}")]
pub struct ConfigError {
    /// Variable name.
    pub var: &'static str,
    /// Offending value.
    pub value: String,
    /// What was expected.
    pub reason: &'static str,
}

impl Config {
    /// Reads from the process environment.
    ///
    /// # Errors
    /// [`ConfigError`] naming the first invalid variable.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Reads through any lookup function, so tests don't touch the real environment.
    ///
    /// # Errors
    /// [`ConfigError`] naming the first invalid variable.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let secs = |var: &'static str, default: u64, max: u64| -> Result<Duration, ConfigError> {
            match get(var) {
                None => Ok(Duration::from_secs(default)),
                Some(v) => match v.parse::<u64>() {
                    Ok(n) if (1..=max).contains(&n) => Ok(Duration::from_secs(n)),
                    _ => Err(ConfigError {
                        var,
                        value: v,
                        reason: "expected whole seconds in range",
                    }),
                },
            }
        };
        let addr = match get("APP_ADDR") {
            None => SocketAddr::from(([0, 0, 0, 0], 8080)),
            Some(v) => v.parse().map_err(|_| ConfigError {
                var: "APP_ADDR",
                value: v,
                reason: "expected host:port",
            })?,
        };
        let service_name = get("APP_SERVICE_NAME").unwrap_or_else(|| "my-service".to_owned());
        if service_name.is_empty() || service_name.len() > 64 {
            return Err(ConfigError {
                var: "APP_SERVICE_NAME",
                value: service_name,
                reason: "expected 1-64 characters",
            });
        }
        Ok(Self {
            addr,
            shutdown_grace: secs("APP_SHUTDOWN_GRACE_SECS", 20, 300)?,
            request_timeout: secs("APP_REQUEST_TIMEOUT_SECS", 10, 300)?,
            service_name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults_and_overrides() {
        let c = cfg(&[]).expect("defaults are valid");
        assert_eq!(c.addr.port(), 8080);
        assert_eq!(c.shutdown_grace, Duration::from_secs(20));
        let c = cfg(&[
            ("APP_ADDR", "127.0.0.1:9000"),
            ("APP_SHUTDOWN_GRACE_SECS", "5"),
        ])
        .expect("valid");
        assert_eq!((c.addr.port(), c.shutdown_grace.as_secs()), (9000, 5));
    }

    #[test]
    fn errors_name_the_variable() {
        let e = cfg(&[("APP_REQUEST_TIMEOUT_SECS", "0")]).expect_err("0 is out of range");
        assert_eq!(e.var, "APP_REQUEST_TIMEOUT_SECS");
        assert_eq!(
            cfg(&[("APP_ADDR", "nope")])
                .expect_err("bad addr")
                .to_string(),
            r#"invalid APP_ADDR="nope": expected host:port"#
        );
    }
}
