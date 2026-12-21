//! Zero-copy parser for the Combined Log Format, optionally followed by a request time in
//! seconds (nginx `$request_time`):
//!
//! ```text
//! 203.0.113.9 - - [10/Oct/2024:13:55:36 +0000] "GET /a?b=1 HTTP/1.1" 200 2326 "-" "curl/8.0" 0.012
//! ```

/// One parsed line. Every `&str` borrows from the input line: parsing allocates nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogLine<'a> {
    /// Client address.
    pub ip: &'a str,
    /// Timestamp text, e.g. `10/Oct/2024:13:55:36 +0000`.
    pub time: &'a str,
    /// HTTP method.
    pub method: &'a str,
    /// Path without the query string.
    pub path: &'a str,
    /// Status code.
    pub status: u16,
    /// Response bytes (`-` → 0).
    pub bytes: u64,
    /// User agent.
    pub agent: &'a str,
    /// Request time in microseconds, if present.
    pub micros: Option<u64>,
}

impl LogLine<'_> {
    /// `dd/Mon/yyyy:hh`, for per-hour grouping.
    #[must_use]
    pub fn hour(&self) -> &str {
        self.time.get(..14).unwrap_or(self.time)
    }
}

/// Splits off a `"..."` field (no escapes inside: Apache writes `\"` for quotes, which we keep).
fn quoted(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start().strip_prefix('"')?;
    let mut prev_backslash = false;
    for (i, c) in s.char_indices() {
        match c {
            '\\' => prev_backslash = !prev_backslash,
            '"' if !prev_backslash => return Some((&s[..i], &s[i + 1..])),
            _ => prev_backslash = false,
        }
    }
    None
}

fn word(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    let end = s.find(' ').unwrap_or(s.len());
    if end == 0 {
        None
    } else {
        Some((&s[..end], &s[end..]))
    }
}

/// Parses `0.012` (seconds) into microseconds without going through `f64`.
fn seconds_to_micros(s: &str) -> Option<u64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty() || frac.len() > 6 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u64 = whole.parse().ok()?;
    let frac: u64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<6}").parse().ok()?
    };
    whole.checked_mul(1_000_000)?.checked_add(frac)
}

/// Parses one line; `None` if it is malformed.
#[must_use]
pub fn parse(line: &str) -> Option<LogLine<'_>> {
    let (ip, rest) = word(line)?;
    let (_ident, rest) = word(rest)?;
    let (_user, rest) = word(rest)?;
    let rest = rest.trim_start().strip_prefix('[')?;
    let (time, rest) = rest.split_once(']')?;
    let (request, rest) = quoted(rest)?;
    let mut req = request.split(' ');
    let (method, target) = (req.next()?, req.next()?);
    let path = target.split_once('?').map_or(target, |(p, _)| p);
    let (status, rest) = word(rest)?;
    let status: u16 = status.parse().ok().filter(|s| (100..=599).contains(s))?;
    let (bytes, rest) = word(rest)?;
    let bytes = if bytes == "-" { 0 } else { bytes.parse().ok()? };
    let (_referer, rest) = quoted(rest)?;
    let (agent, rest) = quoted(rest)?;
    let micros = match rest.trim() {
        "" => None,
        t => Some(seconds_to_micros(t)?),
    };
    Some(LogLine {
        ip,
        time,
        method,
        path,
        status,
        bytes,
        agent,
        micros,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"203.0.113.9 - frank [10/Oct/2024:13:55:36 +0000] "GET /a/b?x=1 HTTP/1.1" 200 2326 "https://ref.example/" "Mozilla/5.0 (X11) \"q\"" 0.012"#;

    #[test]
    fn parses_combined_format() {
        let l = parse(LINE).unwrap();
        assert_eq!(
            (l.ip, l.method, l.path, l.status, l.bytes),
            ("203.0.113.9", "GET", "/a/b", 200, 2326)
        );
        assert_eq!(l.agent, r#"Mozilla/5.0 (X11) \"q\""#);
        assert_eq!(l.micros, Some(12_000));
        assert_eq!(l.hour(), "10/Oct/2024:13");
        let no_time = parse(
            r#"::1 - - [01/Jan/2025:00:00:00 +0000] "POST /login HTTP/2.0" 401 - "-" "curl""#,
        )
        .unwrap();
        assert_eq!((no_time.bytes, no_time.micros), (0, None));
    }

    #[test]
    fn rejects_malformed() {
        for bad in [
            "",
            "garbage",
            r#"1.2.3.4 - - [x] "GET / HTTP/1.1" 999 1 "-" "a""#,
            r#"1.2.3.4 - - [x] "GET / HTTP/1.1" 200 1 "-" "unterminated"#,
            r#"1.2.3.4 - - [x] "GET" 200 1 "-" "a""#,
            r#"1.2.3.4 - - [x] "GET / HTTP/1.1" 200 1 "-" "a" 1.2.3"#,
        ] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
        assert_eq!(seconds_to_micros("1.5"), Some(1_500_000));
        assert_eq!(seconds_to_micros("0.0000001"), None);
    }
}
