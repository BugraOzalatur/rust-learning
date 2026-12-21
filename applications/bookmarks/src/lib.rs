//! Bookmark manager on SQLite.
//!
//! - **Migrations**: ordered SQL scripts; `PRAGMA user_version` records how many ran. Each runs in
//!   its own transaction, so a failing migration leaves the schema at the previous version.
//! - **Integrity in the database**: `UNIQUE`, `CHECK`, foreign keys with `ON DELETE CASCADE`
//!   (foreign keys are off by default in SQLite and are enabled per connection).
//! - **Search**: an FTS5 external-content index kept in sync by triggers.
//! - **Injection**: every value is a bound parameter; user search text is additionally quoted
//!   for FTS5's own query syntax.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

/// Errors.
#[derive(Debug, Error)]
pub enum BookmarkError {
    /// URL failed validation.
    #[error(
        "invalid URL {0:?}: must start with http:// or https://, no spaces, at most 2048 bytes"
    )]
    InvalidUrl(String),
    /// Tag failed validation.
    #[error("invalid tag {0:?}: 1-32 characters of a-z, 0-9, '-' or '_'")]
    InvalidTag(String),
    /// URL already stored.
    #[error("already bookmarked: {0}")]
    Duplicate(String),
    /// No bookmark with that id.
    #[error("no bookmark with id {0}")]
    NotFound(i64),
    /// The database file has a newer schema than this program knows.
    #[error("database schema version {found} is newer than supported version {supported}")]
    SchemaTooNew {
        /// Version in the file.
        found: i64,
        /// Latest known.
        supported: i64,
    },
    /// Any other database error.
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
}

/// Ordered migrations. Never edit a released entry: append a new one.
const MIGRATIONS: &[&str] = &[
    // 1: core tables
    "CREATE TABLE bookmarks (
        id         INTEGER PRIMARY KEY,
        url        TEXT NOT NULL UNIQUE CHECK (length(url) <= 2048),
        title      TEXT NOT NULL DEFAULT '',
        created_at INTEGER NOT NULL
    );
    CREATE TABLE tags (
        id   INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE
    );
    CREATE TABLE bookmark_tags (
        bookmark_id INTEGER NOT NULL REFERENCES bookmarks(id) ON DELETE CASCADE,
        tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
        PRIMARY KEY (bookmark_id, tag_id)
    ) WITHOUT ROWID;
    CREATE INDEX bookmark_tags_tag ON bookmark_tags(tag_id);",
    // 2: full-text search over title and url
    "CREATE VIRTUAL TABLE bookmarks_fts USING fts5(title, url, content='bookmarks', content_rowid='id');
    INSERT INTO bookmarks_fts(rowid, title, url) SELECT id, title, url FROM bookmarks;
    CREATE TRIGGER bookmarks_ai AFTER INSERT ON bookmarks BEGIN
        INSERT INTO bookmarks_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
    END;
    CREATE TRIGGER bookmarks_ad AFTER DELETE ON bookmarks BEGIN
        INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.url);
    END;
    CREATE TRIGGER bookmarks_au AFTER UPDATE ON bookmarks BEGIN
        INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.url);
        INSERT INTO bookmarks_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
    END;",
];

/// A stored bookmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// Row id.
    pub id: i64,
    /// URL.
    pub url: String,
    /// Title (may be empty).
    pub title: String,
    /// Sorted tag names.
    pub tags: Vec<String>,
    /// Unix seconds.
    pub created_at: i64,
}

/// The store: one connection.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

fn validate_url(url: &str) -> Result<(), BookmarkError> {
    let ok = (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() > "https://".len()
        && url.len() <= 2048
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Ok(())
    } else {
        Err(BookmarkError::InvalidUrl(url.to_owned()))
    }
}

fn normalize_tag(tag: &str) -> Result<String, BookmarkError> {
    let t = tag.trim().to_lowercase();
    let ok = (1..=32).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if ok {
        Ok(t)
    } else {
        Err(BookmarkError::InvalidTag(tag.to_owned()))
    }
}

/// Turns user text into a safe FTS5 query: every whitespace-separated term becomes a quoted
/// string (with `"` doubled), so operators like `AND`, `NEAR`, `*`, `:` or unbalanced quotes are
/// matched literally instead of being parsed (or raising a syntax error).
#[must_use]
pub fn fts_query(user: &str) -> String {
    user.split_whitespace()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl Store {
    /// Opens (creating if needed) a database file and migrates it.
    ///
    /// # Errors
    /// Database errors or [`BookmarkError::SchemaTooNew`].
    pub fn open(path: &Path) -> Result<Self, BookmarkError> {
        let conn = Connection::open(path)?;
        // WAL: readers don't block the writer. Returns the resulting mode as a row.
        conn.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))?;
        Self::init(conn)
    }

    /// An in-memory database (tests).
    ///
    /// # Errors
    /// Database errors.
    pub fn open_in_memory() -> Result<Self, BookmarkError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, BookmarkError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// Current schema version.
    ///
    /// # Errors
    /// Database errors.
    pub fn schema_version(&self) -> Result<i64, BookmarkError> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    /// Adds a bookmark with tags, atomically.
    ///
    /// # Errors
    /// Validation, duplicate URL, or database errors. Nothing is written on error.
    pub fn add(&mut self, url: &str, title: &str, tags: &[String]) -> Result<i64, BookmarkError> {
        validate_url(url)?;
        let tags: Vec<String> = tags
            .iter()
            .map(|t| normalize_tag(t))
            .collect::<Result<_, _>>()?;
        let tx = self.conn.transaction()?;
        let inserted = tx.execute(
            "INSERT INTO bookmarks (url, title, created_at) VALUES (?1, ?2, ?3) ON CONFLICT(url) DO NOTHING",
            params![url, title.trim(), now()],
        )?;
        if inserted == 0 {
            return Err(BookmarkError::Duplicate(url.to_owned())); // tx dropped => rolled back
        }
        let id = tx.last_insert_rowid();
        attach_tags(&tx, id, &tags)?;
        tx.commit()?;
        Ok(id)
    }

    /// Adds tags to an existing bookmark.
    ///
    /// # Errors
    /// Unknown id, invalid tag, database errors.
    pub fn tag(&mut self, id: i64, tags: &[String]) -> Result<(), BookmarkError> {
        let tags: Vec<String> = tags
            .iter()
            .map(|t| normalize_tag(t))
            .collect::<Result<_, _>>()?;
        let tx = self.conn.transaction()?;
        let exists: Option<i64> = tx
            .query_row("SELECT id FROM bookmarks WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(BookmarkError::NotFound(id));
        }
        attach_tags(&tx, id, &tags)?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes a bookmark (its tag links cascade; unused tags are removed too).
    ///
    /// # Errors
    /// Unknown id or database errors.
    pub fn remove(&mut self, id: i64) -> Result<(), BookmarkError> {
        let tx = self.conn.transaction()?;
        if tx.execute("DELETE FROM bookmarks WHERE id = ?1", [id])? == 0 {
            return Err(BookmarkError::NotFound(id));
        }
        tx.execute(
            "DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM bookmark_tags)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Lists bookmarks, newest first, optionally only those with `tag`.
    ///
    /// # Errors
    /// Database errors.
    pub fn list(&self, tag: Option<&str>) -> Result<Vec<Bookmark>, BookmarkError> {
        let tag = tag.map(str::to_lowercase);
        self.query(
            "SELECT b.id FROM bookmarks b
             WHERE ?1 IS NULL OR EXISTS (
                SELECT 1 FROM bookmark_tags bt JOIN tags t ON t.id = bt.tag_id
                WHERE bt.bookmark_id = b.id AND t.name = ?1)
             ORDER BY b.created_at DESC, b.id DESC",
            params![tag],
        )
    }

    /// Full-text search over titles and URLs, best match first.
    ///
    /// # Errors
    /// Database errors.
    pub fn search(&self, text: &str) -> Result<Vec<Bookmark>, BookmarkError> {
        let q = fts_query(text);
        if q.is_empty() {
            return Ok(Vec::new());
        }
        self.query(
            "SELECT rowid FROM bookmarks_fts WHERE bookmarks_fts MATCH ?1 ORDER BY rank",
            params![q],
        )
    }

    /// Tag names with usage counts.
    ///
    /// # Errors
    /// Database errors.
    pub fn tags(&self) -> Result<Vec<(String, i64)>, BookmarkError> {
        let mut st = self.conn.prepare(
            "SELECT t.name, count(*) FROM tags t JOIN bookmark_tags bt ON bt.tag_id = t.id GROUP BY t.id ORDER BY t.name",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn query(
        &self,
        ids_sql: &str,
        p: impl rusqlite::Params,
    ) -> Result<Vec<Bookmark>, BookmarkError> {
        let mut st = self.conn.prepare(ids_sql)?;
        let ids: Vec<i64> = st.query_map(p, |r| r.get(0))?.collect::<Result<_, _>>()?;
        let mut get = self
            .conn
            .prepare_cached("SELECT id, url, title, created_at FROM bookmarks WHERE id = ?1")?;
        let mut tags = self.conn.prepare_cached(
            "SELECT t.name FROM tags t JOIN bookmark_tags bt ON bt.tag_id = t.id WHERE bt.bookmark_id = ?1 ORDER BY t.name",
        )?;
        ids.into_iter()
            .map(|id| {
                let (id, url, title, created_at) =
                    get.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
                let tags = tags
                    .query_map([id], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                Ok(Bookmark {
                    id,
                    url,
                    title,
                    tags,
                    created_at,
                })
            })
            .collect()
    }
}

fn attach_tags(tx: &Transaction<'_>, id: i64, tags: &[String]) -> Result<(), BookmarkError> {
    for t in tags {
        tx.execute(
            "INSERT INTO tags (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
            [t],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO bookmark_tags (bookmark_id, tag_id) SELECT ?1, id FROM tags WHERE name = ?2",
            params![id, t],
        )?;
    }
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<(), BookmarkError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let supported = i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX);
    if current > supported {
        return Err(BookmarkError::SchemaTooNew {
            found: current,
            supported,
        });
    }
    // Versions are 1-based: migration N sets user_version = N.
    for (version, sql) in (1_i64..)
        .zip(MIGRATIONS)
        .skip(usize::try_from(current).unwrap_or(0))
    {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn add_list_tag_remove() {
        let mut s = Store::open_in_memory().unwrap();
        assert_eq!(s.schema_version().unwrap(), 2);
        let a = s
            .add(
                "https://doc.rust-lang.org/book/",
                "The Rust Book",
                &tags(&["rust", "Docs"]),
            )
            .unwrap();
        let b = s
            .add(
                "https://sqlite.org/fts5.html",
                "SQLite FTS5",
                &tags(&["db"]),
            )
            .unwrap();
        assert!(matches!(
            s.add("https://sqlite.org/fts5.html", "", &[]),
            Err(BookmarkError::Duplicate(_))
        ));
        assert_eq!(
            s.list(Some("DOCS"))
                .unwrap()
                .iter()
                .map(|b| b.id)
                .collect::<Vec<_>>(),
            [a]
        );
        assert_eq!(s.list(None).unwrap().len(), 2);
        s.tag(b, &tags(&["docs"])).unwrap();
        assert_eq!(
            s.tags().unwrap(),
            [("db".into(), 1), ("docs".into(), 2), ("rust".into(), 1)]
        );
        s.remove(a).unwrap();
        assert_eq!(
            s.tags().unwrap(),
            [("db".into(), 1), ("docs".into(), 1)],
            "links cascaded, unused tag dropped"
        );
        assert!(matches!(s.remove(a), Err(BookmarkError::NotFound(_))));
        assert!(matches!(
            s.tag(a, &tags(&["x"])),
            Err(BookmarkError::NotFound(_))
        ));
    }

    #[test]
    fn failed_add_writes_nothing() {
        let mut s = Store::open_in_memory().unwrap();
        assert!(matches!(
            s.add("https://a.example", "", &tags(&["ok", "Not Valid!"])),
            Err(BookmarkError::InvalidTag(_))
        ));
        assert!(matches!(
            s.add("ftp://x", "", &[]),
            Err(BookmarkError::InvalidUrl(_))
        ));
        assert!(matches!(
            s.add("https://a b", "", &[]),
            Err(BookmarkError::InvalidUrl(_))
        ));
        assert!(s.list(None).unwrap().is_empty());
        assert!(s.tags().unwrap().is_empty());
    }

    #[test]
    fn search_ranks_and_is_injection_safe() {
        let mut s = Store::open_in_memory().unwrap();
        s.add("https://tokio.rs", "Tokio async runtime", &[])
            .unwrap();
        s.add("https://docs.rs/rusqlite", "rusqlite: SQLite bindings", &[])
            .unwrap();
        let evil = "https://x.example/?q=1');DROP%20TABLE%20bookmarks;--";
        s.add(evil, "Robert'); DROP TABLE bookmarks;--", &[])
            .unwrap();
        assert_eq!(
            s.search("sqlite").unwrap()[0].url,
            "https://docs.rs/rusqlite"
        );
        assert_eq!(
            s.search("ASYNC").unwrap().len(),
            1,
            "FTS is case-insensitive"
        );
        assert_eq!(
            s.search("DROP TABLE").unwrap()[0].url,
            evil,
            "stored literally, table intact"
        );
        // FTS5 syntax in user input must not error.
        for q in ["\"unbalanced", "AND", "NEAR(", "title:x", "*", "a OR"] {
            assert!(s.search(q).is_ok(), "{q:?}");
        }
        assert!(s.search("   ").unwrap().is_empty());
        assert_eq!(fts_query("a \"b"), "\"a\" \"\"\"b\"");
    }
}
