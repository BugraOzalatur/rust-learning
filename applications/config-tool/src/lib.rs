//! Layered configuration with provenance.
//!
//! Precedence, lowest to highest: built-in defaults < TOML file < environment (`APP_*`) < CLI
//! `--set key=value`. Layers are merged as untyped TOML tables (recording which layer set each
//! key), then deserialized once into the typed [`Config`] and validated.
//!
//! All problems are reported together (unknown keys with suggestions, type errors, invalid
//! values), so a deployment fails once with a full list instead of one error per attempt.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use thiserror::Error;
use toml::{Table, Value};

/// Environment variable prefix. `APP_SERVER__PORT` sets `server.port` (`__` separates levels).
pub const ENV_PREFIX: &str = "APP_";

/// Keys whose values are never printed.
pub const SECRET_KEYS: &[&str] = &["database.url"];

/// Typed configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// HTTP server.
    pub server: Server,
    /// Database.
    pub database: Database,
    /// Logging.
    pub log: Log,
}

/// `[server]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    /// Bind host.
    pub host: String,
    /// Port, 1–65535.
    pub port: u16,
    /// Request timeout in seconds, 1–300.
    pub timeout_secs: u32,
}

/// `[database]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Database {
    /// Connection URL (secret: may contain a password).
    pub url: String,
    /// Pool size, 1–1000.
    pub max_connections: u32,
}

/// `[log]`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Log {
    /// Level.
    pub level: Level,
    /// Emit JSON lines.
    pub json: bool,
}

/// Log level; parsing is case-sensitive lowercase (`"debug"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Errors only.
    Error,
    /// Warnings.
    Warn,
    /// Informational (default).
    Info,
    /// Debugging.
    Debug,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: Server {
                host: "127.0.0.1".into(),
                port: 8080,
                timeout_secs: 30,
            },
            database: Database {
                url: "sqlite://app.db".into(),
                max_connections: 10,
            },
            log: Log {
                level: Level::Info,
                json: false,
            },
        }
    }
}

/// Where a value came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Built-in default.
    Default,
    /// Config file.
    File(String),
    /// Environment variable.
    Env(String),
    /// Command-line `--set`.
    Cli,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::File(p) => write!(f, "file {p}"),
            Self::Env(v) => write!(f, "env {v}"),
            Self::Cli => f.write_str("--set"),
        }
    }
}

/// Every problem found.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid configuration:\n{}", .0.iter().map(|p| format!("  - {p}")).collect::<Vec<_>>().join("\n"))]
pub struct ConfigErrors(pub Vec<String>);

/// Builder that accumulates layers.
#[derive(Debug)]
pub struct Loader {
    table: Table,
    sources: BTreeMap<String, Source>,
    problems: Vec<String>,
}

/// The result: typed config plus provenance of every leaf key.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// Effective configuration.
    pub config: Config,
    /// Dotted key → source.
    pub sources: BTreeMap<String, Source>,
    table: Table,
}

fn defaults_table() -> Table {
    // Round-trip through text: the defaults are defined once, as Rust values.
    toml::from_str(&toml::to_string(&Config::default()).unwrap_or_default()).unwrap_or_default()
}

fn leaves(t: &Table, prefix: &str, out: &mut Vec<String>) {
    for (k, v) in t {
        let key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            Value::Table(sub) => leaves(sub, &key, out),
            _ => out.push(key),
        }
    }
}

/// Parses a raw string as a TOML value (`8080` → integer, `true` → bool), else a string.
fn scalar(raw: &str) -> Value {
    toml::from_str::<Table>(&format!("v = {raw}"))
        .ok()
        .and_then(|mut t| t.remove("v"))
        .unwrap_or_else(|| Value::String(raw.to_owned()))
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != *cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Closest known key: edit distance ≤ 3, or a known key in the same section that extends it
/// (`server.timeout` → `server.timeout_secs`).
fn suggest<'k>(key: &str, known: &'k [String]) -> Option<&'k String> {
    known
        .iter()
        .map(|k| (levenshtein(key, k), k))
        .filter(|(d, k)| *d <= 3 || k.starts_with(key))
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k)
}

impl Default for Loader {
    fn default() -> Self {
        Self::new()
    }
}

impl Loader {
    /// Starts from the built-in defaults.
    #[must_use]
    pub fn new() -> Self {
        let table = defaults_table();
        let mut keys = Vec::new();
        leaves(&table, "", &mut keys);
        let sources = keys.into_iter().map(|k| (k, Source::Default)).collect();
        Self {
            table,
            sources,
            problems: Vec::new(),
        }
    }

    fn set(&mut self, dotted: &str, value: Value, source: &Source) {
        let parts: Vec<&str> = dotted.split('.').collect();
        let Some((last, parents)) = parts.split_last() else {
            return;
        };
        let mut t = &mut self.table;
        for p in parents {
            let entry = t
                .entry((*p).to_owned())
                .or_insert_with(|| Value::Table(Table::new()));
            if !entry.is_table() {
                *entry = Value::Table(Table::new()); // a scalar replaced by a section: the later layer wins
            }
            let Value::Table(sub) = entry else { return };
            t = sub;
        }
        if let Value::Table(sub) = &value {
            for (k, v) in sub {
                self.set(&format!("{dotted}.{k}"), v.clone(), source);
            }
            return;
        }
        t.insert((*last).to_owned(), value);
        self.sources.insert(dotted.to_owned(), source.clone());
    }

    /// Merges a TOML document. Parse errors are collected with line context.
    #[must_use]
    pub fn file(mut self, name: &str, text: &str) -> Self {
        match toml::from_str::<Table>(text) {
            Ok(t) => {
                let src = Source::File(name.to_owned());
                for (k, v) in t {
                    self.set(&k, v, &src);
                }
            }
            Err(e) => self.problems.push(format!("{name}: {}", e.message())),
        }
        self
    }

    /// Merges `APP_*` variables from `vars` (pass `std::env::vars()` in production).
    #[must_use]
    pub fn env(mut self, vars: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut vars: Vec<_> = vars
            .into_iter()
            .filter(|(k, _)| k.starts_with(ENV_PREFIX))
            .collect();
        vars.sort(); // deterministic order regardless of the process environment
        for (k, v) in vars {
            let dotted = k[ENV_PREFIX.len()..].to_lowercase().replace("__", ".");
            self.set(&dotted, scalar(&v), &Source::Env(k));
        }
        self
    }

    /// Merges `key=value` overrides.
    #[must_use]
    pub fn overrides(mut self, sets: &[String]) -> Self {
        for s in sets {
            match s.split_once('=') {
                Some((k, v)) if !k.trim().is_empty() => {
                    self.set(k.trim(), scalar(v.trim()), &Source::Cli);
                }
                _ => self
                    .problems
                    .push(format!("--set {s:?}: expected key=value")),
            }
        }
        self
    }

    /// Validates and produces the typed configuration.
    ///
    /// # Errors
    /// [`ConfigErrors`] listing every problem.
    pub fn load(mut self) -> Result<Loaded, ConfigErrors> {
        let mut known = Vec::new();
        leaves(&defaults_table(), "", &mut known);
        let mut present = Vec::new();
        leaves(&self.table, "", &mut present);
        for key in present.iter().filter(|k| !known.contains(k)) {
            let src = self
                .sources
                .get(key)
                .map_or_else(String::new, |s| format!(" (from {s})"));
            let hint =
                suggest(key, &known).map_or_else(String::new, |k| format!("; did you mean `{k}`?"));
            self.problems
                .push(format!("unknown key `{key}`{src}{hint}"));
        }
        // Remove unknown keys so type checking still runs on the rest and reports its own errors.
        let mut clean = self.table.clone();
        for key in present.iter().filter(|k| !known.contains(k)) {
            remove_path(&mut clean, &key.split('.').collect::<Vec<_>>());
        }
        // Type errors, reported per key with the source that set it.
        let mut type_errors = 0;
        for key in &known {
            if let Some(err) = type_error(&clean, key) {
                let src = self
                    .sources
                    .get(key)
                    .map_or_else(String::new, |s| format!(" (from {s})"));
                self.problems.push(format!("`{key}`{src}: {err}"));
                type_errors += 1;
            }
        }
        // Unknown keys were stripped from `clean`, so semantic checks can still run; only type
        // errors make the typed value impossible to build.
        let config = if type_errors == 0 {
            match clean.clone().try_into::<Config>() {
                Ok(c) => {
                    self.problems.extend(validate(&c));
                    Some(c)
                }
                Err(e) => {
                    self.problems.push(e.message().to_owned());
                    None
                }
            }
        } else {
            None
        };
        let Some(config) = config.filter(|_| self.problems.is_empty()) else {
            return Err(ConfigErrors(self.problems));
        };
        self.sources.retain(|k, _| known.contains(k));
        Ok(Loaded {
            config,
            sources: self.sources,
            table: clean,
        })
    }
}

/// Removes a dotted path. Recursion instead of a `&mut` cursor loop keeps the borrow checker happy.
fn remove_path(t: &mut Table, parts: &[&str]) {
    match parts {
        [] => {}
        [last] => {
            t.remove(*last);
        }
        [first, rest @ ..] => {
            if let Some(Value::Table(sub)) = t.get_mut(*first) {
                remove_path(sub, rest);
            }
        }
    }
}

/// Checks one leaf by deserializing a copy of the defaults with only that leaf replaced.
fn type_error(table: &Table, key: &str) -> Option<String> {
    let (section, field) = key.split_once('.')?;
    let v = table.get(section)?.as_table()?.get(field)?.clone();
    let mut probe = defaults_table();
    probe
        .get_mut(section)?
        .as_table_mut()?
        .insert(field.to_owned(), v.clone());
    match probe.try_into::<Config>() {
        Ok(_) => None,
        Err(e) => Some(format!(
            "{} (got {v})",
            e.message().lines().next().unwrap_or("invalid value")
        )),
    }
}

/// Semantic rules beyond types.
#[must_use]
pub fn validate(c: &Config) -> Vec<String> {
    let mut p = Vec::new();
    if c.server.host.trim().is_empty() {
        p.push("`server.host` must not be empty".to_owned());
    }
    if c.server.port == 0 {
        p.push("`server.port` must be 1-65535".to_owned());
    }
    if !(1..=300).contains(&c.server.timeout_secs) {
        p.push(format!(
            "`server.timeout_secs` must be 1-300, got {}",
            c.server.timeout_secs
        ));
    }
    if !(1..=1000).contains(&c.database.max_connections) {
        p.push(format!(
            "`database.max_connections` must be 1-1000, got {}",
            c.database.max_connections
        ));
    }
    if !["postgres://", "postgresql://", "sqlite://"]
        .iter()
        .any(|s| c.database.url.starts_with(s))
    {
        // Don't echo the URL: it may contain a password.
        p.push("`database.url` must start with postgres://, postgresql:// or sqlite://".to_owned());
    }
    p
}

impl Loaded {
    /// `key = value  # source` lines, secrets redacted.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (key, src) in &self.sources {
            let value = if SECRET_KEYS.contains(&key.as_str()) {
                "\"<redacted>\"".to_owned()
            } else {
                self.get(key).map_or_else(String::new, |v| v.to_string())
            };
            out.push_str(&format!("{key} = {value}  # {src}\n"));
        }
        out
    }

    /// Raw value of a dotted key (secrets included: callers decide whether to print).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        let (section, field) = key.split_once('.')?;
        self.table.get(section)?.as_table()?.get(field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn precedence_and_provenance() {
        let file = "[server]\nport = 9000\nhost = \"0.0.0.0\"\n[log]\nlevel = \"debug\"\n";
        let l = Loader::new()
            .file("app.toml", file)
            .env(env(&[
                ("APP_SERVER__PORT", "9100"),
                ("APP_LOG__JSON", "true"),
                ("HOME", "/x"),
            ]))
            .overrides(&["server.port=9200".into()])
            .load()
            .unwrap();
        assert_eq!(l.config.server.port, 9200);
        assert_eq!(l.config.server.host, "0.0.0.0");
        assert_eq!(l.config.log.level, Level::Debug);
        assert!(l.config.log.json);
        assert_eq!(l.sources["server.port"], Source::Cli);
        assert_eq!(l.sources["server.host"], Source::File("app.toml".into()));
        assert_eq!(l.sources["log.json"], Source::Env("APP_LOG__JSON".into()));
        assert_eq!(l.sources["server.timeout_secs"], Source::Default);
    }

    #[test]
    fn reports_all_problems_at_once() {
        let file = "[server]\nprot = 1\nport = \"eighty\"\n[database]\nmax_connections = 0\n";
        let err = Loader::new()
            .file("app.toml", file)
            .env(env(&[("APP_LOG__LEVL", "info")]))
            .overrides(&["oops".into()])
            .load()
            .unwrap_err();
        let all = err.0.join("\n");
        assert!(
            all.contains(
                "unknown key `server.prot` (from file app.toml); did you mean `server.port`?"
            ),
            "{all}"
        );
        assert!(
            all.contains(
                "unknown key `log.levl` (from env APP_LOG__LEVL); did you mean `log.level`?"
            ),
            "{all}"
        );
        assert!(all.contains("`server.port` (from file app.toml)"), "{all}");
        assert!(all.contains("--set \"oops\": expected key=value"), "{all}");
        assert_eq!(err.0.len(), 4, "{all}");
    }

    #[test]
    fn semantic_validation_and_redaction() {
        let err = Loader::new()
            .overrides(&[
                "database.url=mysql://user:hunter2@db".into(),
                "server.timeout_secs=0".into(),
            ])
            .load()
            .unwrap_err();
        assert_eq!(err.0.len(), 2);
        assert!(
            !err.to_string().contains("hunter2"),
            "secret leaked in error"
        );
        let ok = Loader::new()
            .overrides(&["database.url=postgres://u:hunter2@db/app".into()])
            .load()
            .unwrap();
        let shown = ok.render();
        assert!(shown.contains("database.url = \"<redacted>\"  # --set"));
        assert!(!shown.contains("hunter2"));
        assert!(!format!("{:?}", ok.sources).contains("hunter2"));
    }

    #[test]
    fn env_values_are_typed_and_strings_fall_back() {
        let l = Loader::new()
            .env(env(&[
                ("APP_SERVER__HOST", "example.org"),
                ("APP_SERVER__PORT", "81"),
            ]))
            .load()
            .unwrap();
        assert_eq!(
            (l.config.server.host.as_str(), l.config.server.port),
            ("example.org", 81)
        );
        assert_eq!(levenshtein("kitten", "sitting"), 3);
    }
}
