//! Contact book: validated fields ([`Email`], [`Phone`]), search, and a CSV file store.

pub mod csv;

use std::fmt;
use std::path::Path;
use thiserror::Error;

/// Validation and storage errors.
#[derive(Debug, Error)]
pub enum ContactError {
    /// Name empty or longer than 100 characters.
    #[error("name must be 1-100 characters")]
    Name,
    /// Email failed the structural check.
    #[error("invalid email address {0:?}")]
    Email(String),
    /// Phone failed validation.
    #[error("invalid phone number {0:?} (7-15 digits; may contain + - ( ) and spaces)")]
    Phone(String),
    /// Email already in the book.
    #[error("a contact with email {0} already exists")]
    Duplicate(String),
    /// CSV row with the wrong number of fields or invalid values.
    #[error("row {row}: {source}")]
    Row {
        /// 1-based data row (header excluded).
        row: usize,
        /// Cause.
        #[source]
        source: Box<ContactError>,
    },
    /// Wrong column count.
    #[error("expected 3 columns (name,email,phone), found {0}")]
    Columns(usize),
    /// Malformed CSV.
    #[error(transparent)]
    Csv(#[from] csv::CsvError),
    /// File I/O.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// A structurally valid email address, with the domain lowercased.
///
/// Deliberately *not* full RFC 5322 validation (which accepts surprising forms): one `@`,
/// non-empty local part, a domain with a dot and no empty labels, no whitespace. The only
/// real proof is a confirmation email.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Email(String);

impl Email {
    /// Validates and normalizes.
    ///
    /// # Errors
    /// [`ContactError::Email`].
    pub fn parse(s: &str) -> Result<Self, ContactError> {
        let s = s.trim();
        let bad = || ContactError::Email(s.to_owned());
        let (local, domain) = s.split_once('@').ok_or_else(bad)?;
        let ok = !local.is_empty()
            && local.len() <= 64
            && s.len() <= 254
            && !domain.contains('@')
            && domain.contains('.')
            && domain
                .split('.')
                .all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
            && !s.chars().any(char::is_whitespace);
        if ok {
            Ok(Self(format!("{local}@{}", domain.to_lowercase())))
        } else {
            Err(bad())
        }
    }

    /// The address.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A phone number as entered, validated to contain 7–15 digits (E.164 allows at most 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone(String);

impl Phone {
    /// Validates.
    ///
    /// # Errors
    /// [`ContactError::Phone`].
    pub fn parse(s: &str) -> Result<Self, ContactError> {
        let s = s.trim();
        let digits = s.chars().filter(char::is_ascii_digit).count();
        let allowed = s.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c));
        let plus_ok = s.rfind('+').is_none_or(|i| i == 0);
        if allowed && plus_ok && (7..=15).contains(&digits) {
            Ok(Self(s.to_owned()))
        } else {
            Err(ContactError::Phone(s.to_owned()))
        }
    }

    /// As entered.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A contact. Fields are private so every `Contact` is valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    name: String,
    email: Email,
    phone: Option<Phone>,
}

impl Contact {
    /// Validates all fields. An empty phone means "none".
    ///
    /// # Errors
    /// The first invalid field.
    pub fn new(name: &str, email: &str, phone: &str) -> Result<Self, ContactError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(ContactError::Name);
        }
        let phone = if phone.trim().is_empty() {
            None
        } else {
            Some(Phone::parse(phone)?)
        };
        Ok(Self {
            name: name.to_owned(),
            email: Email::parse(email)?,
            phone,
        })
    }
    /// Name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Email.
    #[must_use]
    pub fn email(&self) -> &Email {
        &self.email
    }
    /// Phone, if any.
    #[must_use]
    pub fn phone(&self) -> Option<&Phone> {
        self.phone.as_ref()
    }
}

impl fmt::Display for Contact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} <{}>", self.name, self.email.as_str())?;
        if let Some(p) = &self.phone {
            write!(f, " {}", p.as_str())?;
        }
        Ok(())
    }
}

/// The contact book, sorted by name (case-insensitive), unique by email.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Book {
    contacts: Vec<Contact>,
}

const HEADER: [&str; 3] = ["name", "email", "phone"];

impl Book {
    /// Adds a contact, keeping the book sorted.
    ///
    /// # Errors
    /// [`ContactError::Duplicate`] if the email exists.
    pub fn add(&mut self, c: Contact) -> Result<(), ContactError> {
        if self.contacts.iter().any(|x| x.email == c.email) {
            return Err(ContactError::Duplicate(c.email.0));
        }
        let key = c.name.to_lowercase();
        let at = self
            .contacts
            .partition_point(|x| x.name.to_lowercase() <= key);
        self.contacts.insert(at, c);
        Ok(())
    }

    /// Removes by email; returns whether something was removed.
    pub fn remove(&mut self, email: &str) -> bool {
        let Ok(email) = Email::parse(email) else {
            return false;
        };
        let before = self.contacts.len();
        self.contacts.retain(|c| c.email != email);
        before != self.contacts.len()
    }

    /// Case-insensitive substring search over name, email and phone digits.
    pub fn search<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Contact> {
        let q = query.to_lowercase();
        let q_digits: String = query.chars().filter(char::is_ascii_digit).collect();
        self.contacts.iter().filter(move |c| {
            c.name.to_lowercase().contains(&q)
                || c.email.0.to_lowercase().contains(&q)
                || (!q_digits.is_empty()
                    && c.phone.as_ref().is_some_and(|p| {
                        p.0.chars()
                            .filter(char::is_ascii_digit)
                            .collect::<String>()
                            .contains(&q_digits)
                    }))
        })
    }

    /// All contacts in order.
    #[must_use]
    pub fn all(&self) -> &[Contact] {
        &self.contacts
    }

    /// Parses CSV with a `name,email,phone` header. Every row is validated.
    ///
    /// # Errors
    /// CSV, column-count, validation (with row number) or duplicate errors.
    pub fn from_csv(text: &str) -> Result<Self, ContactError> {
        let mut book = Self::default();
        for (i, rec) in csv::parse(text)?.into_iter().enumerate() {
            if i == 0 && rec.iter().map(String::as_str).eq(HEADER) {
                continue;
            }
            let row_err = |e| ContactError::Row {
                row: i,
                source: Box::new(e),
            };
            let [name, email, phone] = rec.as_slice() else {
                return Err(row_err(ContactError::Columns(rec.len())));
            };
            book.add(Contact::new(name, email, phone).map_err(row_err)?)
                .map_err(row_err)?;
        }
        Ok(book)
    }

    /// Serializes to CSV with a header. `spreadsheet_safe` applies [`csv::spreadsheet_safe`].
    #[must_use]
    pub fn to_csv(&self, spreadsheet_safe: bool) -> String {
        let mut out = csv::write_record(&HEADER);
        for c in &self.contacts {
            let fields = [
                c.name.as_str(),
                c.email.as_str(),
                c.phone.as_ref().map_or("", Phone::as_str),
            ];
            if spreadsheet_safe {
                out.push_str(&csv::write_record(&fields.map(csv::spreadsheet_safe)));
            } else {
                out.push_str(&csv::write_record(&fields));
            }
        }
        out
    }

    /// Loads from a file; a missing file is an empty book.
    ///
    /// # Errors
    /// I/O (other than not-found) or parse errors.
    pub fn load(path: &Path) -> Result<Self, ContactError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_csv(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Saves atomically: write a temporary file next to the target, then rename over it,
    /// so a crash never leaves a half-written book.
    ///
    /// # Errors
    /// I/O errors.
    pub fn save(&self, path: &Path) -> Result<(), ContactError> {
        let tmp = path.with_extension("csv.tmp");
        std::fs::write(&tmp, self.to_csv(false))?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation() {
        assert_eq!(
            Email::parse(" Ada@Example.COM ").unwrap().as_str(),
            "Ada@example.com"
        );
        for bad in [
            "", "a", "a@", "@b.c", "a@b", "a@b..c", "a b@c.d", "a@b@c.d", "a@-.c d",
        ] {
            assert!(Email::parse(bad).is_err(), "{bad:?} accepted");
        }
        assert!(Phone::parse("+1 (555) 010-9999").is_ok());
        for bad in ["123", "555-CALL-NOW", "1+5550109999", "1234567890123456"] {
            assert!(Phone::parse(bad).is_err(), "{bad:?} accepted");
        }
        assert!(matches!(
            Contact::new("  ", "a@b.c", ""),
            Err(ContactError::Name)
        ));
    }

    #[test]
    fn book_sorted_unique_searchable() {
        let mut b = Book::default();
        b.add(Contact::new("zoe", "z@x.io", "").unwrap()).unwrap();
        b.add(Contact::new("Adam", "adam@x.io", "+44 20 7946 0000").unwrap())
            .unwrap();
        b.add(Contact::new("bob", "bob@x.io", "").unwrap()).unwrap();
        assert_eq!(
            b.all().iter().map(Contact::name).collect::<Vec<_>>(),
            ["Adam", "bob", "zoe"]
        );
        assert!(
            matches!(
                b.add(Contact::new("Other", "ADAM@X.IO", "").unwrap()),
                Ok(())
            ),
            "local part is case-sensitive"
        );
        assert!(matches!(
            b.add(Contact::new("Dup", "adam@X.io", "").unwrap()),
            Err(ContactError::Duplicate(_))
        ));
        assert_eq!(b.search("ADA").count(), 2, "Adam and ADAM@x.io");
        assert_eq!(b.search("7946").next().map(Contact::name), Some("Adam"));
        assert_eq!(
            b.search("(20) 7946").count(),
            1,
            "phone search ignores formatting"
        );
        assert!(b.remove("bob@X.io"));
        assert!(!b.remove("bob@x.io"));
    }

    #[test]
    fn csv_round_trip_and_row_errors() {
        let mut b = Book::default();
        b.add(Contact::new("Doe, \"JJ\" Jane", "jane@doe.org", "555 0100 999").unwrap())
            .unwrap();
        b.add(Contact::new("=cmd", "x@y.zz", "").unwrap()).unwrap();
        assert_eq!(Book::from_csv(&b.to_csv(false)).unwrap(), b);
        assert!(b.to_csv(true).contains("'=cmd"));
        let err = Book::from_csv("name,email,phone\nok,ok@x.io,\nbad,not-an-email,\n").unwrap_err();
        assert_eq!(
            err.to_string(),
            "row 2: invalid email address \"not-an-email\""
        );
        assert!(matches!(
            Book::from_csv("a,b\n"),
            Err(ContactError::Row { row: 0, .. })
        ));
    }
}
