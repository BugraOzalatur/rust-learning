//! Conversion traits: `From`/`Into`, `TryFrom`, `AsRef`, `FromStr`, and `Cow`.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

// ANCHOR: try_from
/// A TCP port that can't be 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port(u16);

/// Why a value isn't a valid [`Port`].
#[derive(Debug, PartialEq, Eq)]
pub enum PortError {
    /// Not a number in `0..=65535`.
    NotANumber,
    /// Zero is reserved.
    Zero,
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotANumber => "not a port number",
            Self::Zero => "port 0 is reserved",
        })
    }
}

impl std::error::Error for PortError {}

impl TryFrom<u32> for Port {
    type Error = PortError;
    fn try_from(v: u32) -> Result<Self, PortError> {
        // `u16::try_from` instead of `as u16`: 70000 is an error, not a silent 4464.
        match u16::try_from(v) {
            Ok(0) => Err(PortError::Zero),
            Ok(p) => Ok(Self(p)),
            Err(_) => Err(PortError::NotANumber),
        }
    }
}

impl FromStr for Port {
    type Err = PortError;
    fn from_str(s: &str) -> Result<Self, PortError> {
        let n: u32 = s.trim().parse().map_err(|_| PortError::NotANumber)?;
        Self::try_from(n)
    }
}

impl From<Port> for u16 {
    fn from(p: Port) -> u16 {
        p.0
    }
}
// ANCHOR_END: try_from

// ANCHOR: as_ref
/// Accepts `&str`, `String`, `&Path`, `PathBuf`, `&OsStr`, ... without forcing callers to convert.
pub fn file_name_len(path: impl AsRef<std::path::Path>) -> usize {
    path.as_ref().file_name().map_or(0, |n| n.len())
}
// ANCHOR_END: as_ref

// ANCHOR: cow
/// Replaces tabs with spaces, allocating only when the input contains a tab.
#[must_use]
pub fn expand_tabs(s: &str) -> Cow<'_, str> {
    if s.contains('\t') {
        Cow::Owned(s.replace('\t', "    "))
    } else {
        Cow::Borrowed(s)
    }
}
// ANCHOR_END: cow

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(Port::try_from(8080), Ok(Port(8080)));
        assert_eq!(Port::try_from(70_000), Err(PortError::NotANumber));
        assert_eq!(Port::try_from(0), Err(PortError::Zero));
        assert_eq!(" 443 ".parse::<Port>().map(u16::from), Ok(443));
        assert_eq!("http".parse::<Port>(), Err(PortError::NotANumber));
        assert_eq!(PortError::Zero.to_string(), "port 0 is reserved");

        assert_eq!(file_name_len("dir/report.csv"), 10);
        assert_eq!(file_name_len(String::from("a.txt")), 5);
        assert_eq!(file_name_len(std::path::PathBuf::from("/")), 0);

        assert!(matches!(expand_tabs("no tabs"), Cow::Borrowed(_)));
        assert_eq!(expand_tabs("a\tb"), "a    b");
    }
}
