//! Domain: a library lends books. Rules live here and nowhere else.

/// ISBN-13 with a valid checksum.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Isbn(String);

impl Isbn {
    /// Parses an ISBN-13 (dashes and spaces allowed) and verifies the check digit.
    ///
    /// # Errors
    /// [`DomainError::InvalidIsbn`].
    pub fn parse(s: &str) -> Result<Self, DomainError> {
        let digits: Vec<u32> = s
            .chars()
            .filter(|c| *c != '-' && *c != ' ')
            .map(|c| c.to_digit(10))
            .collect::<Option<_>>()
            .ok_or_else(|| DomainError::InvalidIsbn(s.to_owned()))?;
        if digits.len() != 13 {
            return Err(DomainError::InvalidIsbn(s.to_owned()));
        }
        let sum: u32 = digits
            .iter()
            .enumerate()
            .map(|(i, d)| if i % 2 == 0 { *d } else { d * 3 })
            .sum();
        if !sum.is_multiple_of(10) {
            return Err(DomainError::InvalidIsbn(s.to_owned()));
        }
        Ok(Self(
            digits
                .iter()
                .map(|d| char::from_digit(*d, 10).unwrap_or('0'))
                .collect(),
        ))
    }

    /// Canonical 13-digit form.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A book copy and who has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// Identity.
    pub isbn: Isbn,
    /// Title.
    pub title: String,
    /// Current borrower, if lent out.
    pub borrower: Option<String>,
}

/// Maximum books one member may hold at a time.
pub const MAX_LOANS_PER_MEMBER: usize = 3;

/// Business rule violations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    /// Bad ISBN.
    #[error("invalid ISBN {0:?}")]
    InvalidIsbn(String),
    /// Already lent.
    #[error("book is already lent to someone")]
    AlreadyLent,
    /// Not lent.
    #[error("book is not lent out")]
    NotLent,
    /// Limit reached.
    #[error("member already has {MAX_LOANS_PER_MEMBER} books")]
    LoanLimit,
}

impl Book {
    /// Lends the book to `member`, who currently holds `held` books.
    ///
    /// # Errors
    /// [`DomainError::AlreadyLent`] or [`DomainError::LoanLimit`].
    pub fn lend(&mut self, member: &str, held: usize) -> Result<(), DomainError> {
        if self.borrower.is_some() {
            return Err(DomainError::AlreadyLent);
        }
        if held >= MAX_LOANS_PER_MEMBER {
            return Err(DomainError::LoanLimit);
        }
        self.borrower = Some(member.to_owned());
        Ok(())
    }

    /// Marks the book returned.
    ///
    /// # Errors
    /// [`DomainError::NotLent`].
    pub fn give_back(&mut self) -> Result<String, DomainError> {
        self.borrower.take().ok_or(DomainError::NotLent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isbn_checksum() {
        assert_eq!(
            Isbn::parse("978-0-306-40615-7").map(|i| i.as_str().to_owned()),
            Ok("9780306406157".into())
        );
        assert!(Isbn::parse("978-0-306-40615-8").is_err());
        assert!(Isbn::parse("12345").is_err());
    }

    #[test]
    fn lending_rules() {
        let mut b = Book {
            isbn: Isbn::parse("9780306406157").expect("valid"),
            title: "T".into(),
            borrower: None,
        };
        assert_eq!(b.lend("ada", 3), Err(DomainError::LoanLimit));
        b.lend("ada", 0).expect("ok");
        assert_eq!(b.lend("bob", 0), Err(DomainError::AlreadyLent));
        assert_eq!(b.give_back(), Ok("ada".into()));
        assert_eq!(b.give_back(), Err(DomainError::NotLent));
    }
}
