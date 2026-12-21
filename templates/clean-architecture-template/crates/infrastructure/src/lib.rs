//! Adapters for the application's ports.

use application::{BookRepository, RepoError};
use domain::{Book, Isbn};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// In-memory adapter (tests, demos).
#[derive(Debug, Default)]
pub struct InMemoryBooks(BTreeMap<Isbn, Book>);

impl BookRepository for InMemoryBooks {
    fn find(&self, isbn: &Isbn) -> Result<Option<Book>, RepoError> {
        Ok(self.0.get(isbn).cloned())
    }
    fn count_lent_to(&self, member: &str) -> Result<usize, RepoError> {
        Ok(self
            .0
            .values()
            .filter(|b| b.borrower.as_deref() == Some(member))
            .count())
    }
    fn save(&mut self, book: &Book) -> Result<(), RepoError> {
        self.0.insert(book.isbn.clone(), book.clone());
        Ok(())
    }
}

/// File adapter: tab-separated `isbn<TAB>borrower<TAB>title` lines, rewritten atomically
/// (write to a temp file, then rename) on every save.
#[derive(Debug)]
pub struct FileBooks {
    path: PathBuf,
    mem: InMemoryBooks,
}

impl FileBooks {
    /// Opens or creates the store.
    ///
    /// # Errors
    /// I/O failure or a corrupt line.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, RepoError> {
        let path = path.into();
        let mut mem = InMemoryBooks::default();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                for (n, line) in text.lines().enumerate() {
                    let corrupt =
                        || RepoError(format!("{}: corrupt line {}", path.display(), n + 1));
                    let mut f = line.splitn(3, '\t');
                    let (isbn, who, title) = (
                        f.next().ok_or_else(corrupt)?,
                        f.next().ok_or_else(corrupt)?,
                        f.next().ok_or_else(corrupt)?,
                    );
                    let isbn = Isbn::parse(isbn).map_err(|_| corrupt())?;
                    let borrower = (!who.is_empty()).then(|| who.to_owned());
                    mem.0.insert(
                        isbn.clone(),
                        Book {
                            isbn,
                            title: title.to_owned(),
                            borrower,
                        },
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(RepoError(format!("{}: {e}", path.display()))),
        }
        Ok(Self { path, mem })
    }

    fn persist(&self) -> Result<(), RepoError> {
        let mut out = String::new();
        for b in self.mem.0.values() {
            // Tabs/newlines in user text would corrupt the format; replace them.
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                b.isbn.as_str(),
                clean(b.borrower.as_deref().unwrap_or("")),
                clean(&b.title)
            ));
        }
        let tmp = self.path.with_extension("tmp");
        let io = |e: std::io::Error| RepoError(format!("{}: {e}", self.path.display()));
        std::fs::write(&tmp, out).map_err(io)?;
        std::fs::rename(&tmp, &self.path).map_err(io)
    }
}

impl BookRepository for FileBooks {
    fn find(&self, isbn: &Isbn) -> Result<Option<Book>, RepoError> {
        self.mem.find(isbn)
    }
    fn count_lent_to(&self, member: &str) -> Result<usize, RepoError> {
        self.mem.count_lent_to(member)
    }
    fn save(&mut self, book: &Book) -> Result<(), RepoError> {
        self.mem.save(book)?;
        self.persist()
    }
}
