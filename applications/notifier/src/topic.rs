//! Topic names and patterns.
//!
//! Topics are dot-separated segments: `orders.eu.created`. In patterns, `*` matches exactly one
//! segment and `#` (only as the last segment) matches zero or more. The rules follow AMQP topic
//! exchanges.

/// Valid topic: 1–128 bytes, segments of `[a-z0-9_-]`, no empty segments.
#[must_use]
pub fn valid_topic(t: &str) -> bool {
    t.len() <= 128
        && !t.is_empty()
        && t.split('.').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        })
}

/// Valid pattern: like a topic, with `*` segments and an optional final `#`.
#[must_use]
pub fn valid_pattern(p: &str) -> bool {
    let segs: Vec<&str> = p.split('.').collect();
    p.len() <= 128
        && segs.iter().enumerate().all(|(i, s)| match *s {
            "*" => true,
            "#" => i == segs.len() - 1,
            s => valid_topic(s),
        })
}

/// Whether `topic` matches `pattern`.
#[must_use]
pub fn matches(pattern: &str, topic: &str) -> bool {
    let mut p = pattern.split('.');
    let mut t = topic.split('.');
    loop {
        match (p.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("*"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        assert!(matches("orders.created", "orders.created"));
        assert!(!matches("orders.created", "orders.updated"));
        assert!(matches("orders.*", "orders.created"));
        assert!(
            !matches("orders.*", "orders.eu.created"),
            "* is exactly one segment"
        );
        assert!(!matches("orders.*", "orders"));
        assert!(matches("orders.#", "orders"), "# matches zero segments");
        assert!(matches("orders.#", "orders.eu.created"));
        assert!(matches("#", "anything.at.all"));
        assert!(matches("*.created", "users.created"));
        assert!(!matches("orders", "orders.created"));
    }

    #[test]
    fn validation() {
        assert!(valid_topic("orders.eu-west.created_v2"));
        for bad in ["", "Orders", "a..b", ".a", "a.", "a b", "a.*"] {
            assert!(!valid_topic(bad), "{bad:?}");
        }
        assert!(valid_pattern("orders.*.created") && valid_pattern("#") && valid_pattern("a.#"));
        assert!(!valid_pattern("a.#.b") && !valid_pattern("a..b"));
    }
}
