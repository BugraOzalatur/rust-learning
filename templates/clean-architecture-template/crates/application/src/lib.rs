//! Use cases and the ports they need. No I/O here.

use domain::{Book, DomainError, Isbn};

/// Port: book storage. Two adapters exist in `infrastructure`.
pub trait BookRepository {
    /// Loads a book.
    ///
    /// # Errors
    /// Storage failure.
    fn find(&self, isbn: &Isbn) -> Result<Option<Book>, RepoError>;
    /// Number of books currently lent to `member`.
    ///
    /// # Errors
    /// Storage failure.
    fn count_lent_to(&self, member: &str) -> Result<usize, RepoError>;
    /// Inserts or replaces.
    ///
    /// # Errors
    /// Storage failure.
    fn save(&mut self, book: &Book) -> Result<(), RepoError>;
}

/// Opaque storage failure.
#[derive(Debug, thiserror::Error)]
#[error("storage: {0}")]
pub struct RepoError(pub String);

/// Use-case failures.
#[derive(Debug, thiserror::Error)]
pub enum UseCaseError {
    /// Rule violation or bad input.
    #[error(transparent)]
    Domain(#[from] DomainError),
    /// Unknown book.
    #[error("no book with ISBN {0}")]
    UnknownBook(String),
    /// Infrastructure.
    #[error(transparent)]
    Repo(#[from] RepoError),
}

/// Adds a book to the catalogue.
///
/// # Errors
/// Invalid ISBN or storage failure.
pub fn add_book(
    repo: &mut impl BookRepository,
    isbn: &str,
    title: &str,
) -> Result<Isbn, UseCaseError> {
    let isbn = Isbn::parse(isbn)?;
    repo.save(&Book {
        isbn: isbn.clone(),
        title: title.trim().to_owned(),
        borrower: None,
    })?;
    Ok(isbn)
}

/// Lends a book, enforcing the per-member limit.
///
/// # Errors
/// Unknown book, rule violation or storage failure.
pub fn lend_book(
    repo: &mut impl BookRepository,
    isbn: &str,
    member: &str,
) -> Result<(), UseCaseError> {
    let isbn = Isbn::parse(isbn)?;
    let mut book = repo
        .find(&isbn)?
        .ok_or_else(|| UseCaseError::UnknownBook(isbn.as_str().to_owned()))?;
    let held = repo.count_lent_to(member)?;
    book.lend(member, held)?;
    repo.save(&book)?;
    Ok(())
}

/// Returns a book; yields who had it.
///
/// # Errors
/// Unknown book, not lent, or storage failure.
pub fn return_book(repo: &mut impl BookRepository, isbn: &str) -> Result<String, UseCaseError> {
    let isbn = Isbn::parse(isbn)?;
    let mut book = repo
        .find(&isbn)?
        .ok_or_else(|| UseCaseError::UnknownBook(isbn.as_str().to_owned()))?;
    let who = book.give_back()?;
    repo.save(&book)?;
    Ok(who)
}
