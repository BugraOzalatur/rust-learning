//! # Chain of responsibility (middleware)
//!
//! **Problem.** Pass a request through a series of handlers. Each one may
//! act on it, modify it, or stop the chain (authentication, rate limiting,
//! validation).
//!
//! **Rust idiom.** A `Vec<Box<dyn Middleware>>` (or closures) where each step
//! returns `Continue` or `Stop(response)`. In async web stacks this is
//! `tower::Layer`/`Service` (used by axum). The structure is the same, with
//! futures added.

use std::collections::HashMap;

/// A request.
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// Path.
    pub path: String,
    /// Headers (lowercase names).
    pub headers: HashMap<String, String>,
    /// Values added by middleware for later steps (for example the authenticated user).
    pub context: HashMap<&'static str, String>,
}

/// A response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// HTTP-like status code.
    pub status: u16,
    /// Body.
    pub body: String,
}

/// What a middleware decided.
#[derive(Debug, PartialEq, Eq)]
pub enum Flow {
    /// Pass to the next step.
    Continue,
    /// Short-circuit with this response.
    Stop(Response),
}

/// One link in the chain.
pub trait Middleware {
    /// Inspects or modifies the request.
    fn handle(&self, req: &mut Request) -> Flow;
}

/// Closures are middleware too.
impl<F: Fn(&mut Request) -> Flow> Middleware for F {
    fn handle(&self, req: &mut Request) -> Flow {
        self(req)
    }
}

/// Rejects requests without a known bearer token; records the user on success.
#[derive(Debug)]
pub struct Auth {
    /// token → user. In real code: hashed tokens, constant-time comparison, a secret store.
    pub tokens: HashMap<String, String>,
}

impl Middleware for Auth {
    fn handle(&self, req: &mut Request) -> Flow {
        let user = req
            .headers
            .get("authorization")
            .and_then(|h| h.strip_prefix("Bearer "))
            .and_then(|t| self.tokens.get(t));
        match user {
            Some(u) => {
                req.context.insert("user", u.clone());
                Flow::Continue
            }
            // Same response for "missing" and "wrong" so that callers can't probe tokens.
            None => Flow::Stop(Response {
                status: 401,
                body: "unauthorized".into(),
            }),
        }
    }
}

/// A pipeline of middleware followed by a final handler.
pub struct Pipeline {
    steps: Vec<Box<dyn Middleware>>,
    handler: Box<dyn Fn(&Request) -> Response>,
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipeline")
            .field("steps", &self.steps.len())
            .finish_non_exhaustive()
    }
}

impl Pipeline {
    /// Creates a pipeline ending in `handler`.
    pub fn new(handler: impl Fn(&Request) -> Response + 'static) -> Self {
        Self {
            steps: Vec::new(),
            handler: Box::new(handler),
        }
    }

    /// Appends a step (runs in insertion order).
    #[must_use]
    pub fn with(mut self, m: impl Middleware + 'static) -> Self {
        self.steps.push(Box::new(m));
        self
    }

    /// Runs the request through the chain.
    pub fn run(&self, mut req: Request) -> Response {
        for step in &self.steps {
            if let Flow::Stop(resp) = step.handle(&mut req) {
                return resp;
            }
        }
        (self.handler)(&req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pipeline() -> Pipeline {
        let path_guard = |req: &mut Request| {
            if req.path.contains("..") {
                Flow::Stop(Response {
                    status: 400,
                    body: "bad path".into(),
                })
            } else {
                Flow::Continue
            }
        };
        let auth = Auth {
            tokens: HashMap::from([("t0k".to_string(), "ada".to_string())]),
        };
        Pipeline::new(|req| Response {
            status: 200,
            body: format!(
                "hello {}",
                req.context.get("user").map_or("?", String::as_str)
            ),
        })
        .with(path_guard)
        .with(auth)
    }

    fn req(path: &str, token: Option<&str>) -> Request {
        let mut r = Request {
            path: path.into(),
            ..Request::default()
        };
        if let Some(t) = token {
            r.headers
                .insert("authorization".into(), format!("Bearer {t}"));
        }
        r
    }

    #[test]
    fn chain_short_circuits_in_order() {
        let p = pipeline();
        assert_eq!(
            p.run(req("/a", Some("t0k"))),
            Response {
                status: 200,
                body: "hello ada".into()
            }
        );
        assert_eq!(p.run(req("/a", Some("wrong"))).status, 401);
        assert_eq!(p.run(req("/a", None)).status, 401);
        // The path guard runs first, so even an authenticated request with ".." is rejected with 400.
        assert_eq!(p.run(req("/../etc", Some("t0k"))).status, 400);
    }
}
