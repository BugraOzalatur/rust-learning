//! Expense tracker: [`Money`] in integer cents, validated [`Date`]s, JSON storage and
//! reports grouped by month and category.

pub mod date;
pub mod money;

pub use date::Date;
pub use money::{Money, MoneyError};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// One expense.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expense {
    /// Stable id.
    pub id: u32,
    /// When.
    pub date: Date,
    /// Positive amount.
    pub amount: Money,
    /// Lowercased category.
    pub category: String,
    /// Optional free text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Ledger errors.
#[derive(Debug, Error)]
pub enum LedgerError {
    /// Amount zero or negative.
    #[error("amount must be positive")]
    NonPositive,
    /// Empty or overlong category.
    #[error("category must be 1-40 characters")]
    Category,
    /// Unknown id.
    #[error("no expense with id {0}")]
    NotFound(u32),
    /// Totals overflowed.
    #[error(transparent)]
    Money(#[from] MoneyError),
    /// Storage.
    #[error("storage: {0}")]
    Io(#[from] std::io::Error),
    /// Corrupt store.
    #[error("corrupt store: {0}")]
    Json(#[from] serde_json::Error),
}

/// All expenses.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    next_id: u32,
    expenses: Vec<Expense>,
}

/// Aggregated totals.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Sum of everything included.
    pub total: Money,
    /// Number of expenses included.
    pub count: usize,
    /// Per category, sorted by name.
    pub by_category: BTreeMap<String, Money>,
    /// Per `YYYY-MM`, chronological.
    pub by_month: BTreeMap<String, Money>,
}

impl Ledger {
    /// Records an expense.
    ///
    /// # Errors
    /// Non-positive amount or invalid category.
    pub fn add(
        &mut self,
        date: Date,
        amount: Money,
        category: &str,
        note: &str,
    ) -> Result<u32, LedgerError> {
        if amount <= Money::ZERO {
            return Err(LedgerError::NonPositive);
        }
        let category = category.trim().to_lowercase();
        if category.is_empty() || category.chars().count() > 40 {
            return Err(LedgerError::Category);
        }
        self.next_id += 1;
        let e = Expense {
            id: self.next_id,
            date,
            amount,
            category,
            note: note.trim().to_owned(),
        };
        // Keep chronological order; equal dates keep insertion order.
        let at = self.expenses.partition_point(|x| x.date <= date);
        self.expenses.insert(at, e);
        Ok(self.next_id)
    }

    /// Removes an expense.
    ///
    /// # Errors
    /// [`LedgerError::NotFound`].
    pub fn remove(&mut self, id: u32) -> Result<Expense, LedgerError> {
        let i = self
            .expenses
            .iter()
            .position(|e| e.id == id)
            .ok_or(LedgerError::NotFound(id))?;
        Ok(self.expenses.remove(i))
    }

    /// Expenses whose month key starts with `month` (`"2024"` or `"2024-03"`), or all.
    pub fn filter<'a>(&'a self, month: Option<&'a str>) -> impl Iterator<Item = &'a Expense> {
        self.expenses
            .iter()
            .filter(move |e| month.is_none_or(|m| e.date.to_string().starts_with(m)))
    }

    /// Totals for the filtered expenses.
    ///
    /// # Errors
    /// [`LedgerError::Money`] on overflow.
    pub fn report(&self, month: Option<&str>) -> Result<Report, LedgerError> {
        let mut r = Report::default();
        for e in self.filter(month) {
            r.total = r.total.checked_add(e.amount)?;
            r.count += 1;
            let c = r.by_category.entry(e.category.clone()).or_default();
            *c = c.checked_add(e.amount)?;
            let m = r.by_month.entry(e.date.month_key()).or_default();
            *m = m.checked_add(e.amount)?;
        }
        Ok(r)
    }

    /// Loads from JSON; a missing file is an empty ledger.
    ///
    /// # Errors
    /// I/O or JSON errors (including invalid dates, rejected during deserialization).
    pub fn load(path: &Path) -> Result<Self, LedgerError> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Saves atomically (temp file + rename).
    ///
    /// # Errors
    /// I/O errors.
    pub fn save(&self, path: &Path) -> Result<(), LedgerError> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }
    fn m(s: &str) -> Money {
        s.parse().unwrap()
    }

    #[test]
    fn report_groups_and_filters() {
        let mut l = Ledger::default();
        l.add(d("2024-03-15"), m("12.30"), "Food", "lunch").unwrap();
        l.add(d("2024-02-01"), m("800"), "rent", "").unwrap();
        l.add(d("2024-03-02"), m("0.70"), " food ", "").unwrap();
        l.add(d("2025-01-01"), m("5"), "fun", "").unwrap();
        assert_eq!(
            l.filter(None).map(|e| e.id).collect::<Vec<_>>(),
            [2, 3, 1, 4],
            "chronological"
        );
        let march = l.report(Some("2024-03")).unwrap();
        assert_eq!((march.total, march.count), (m("13.00"), 2));
        assert_eq!(march.by_category.get("food"), Some(&m("13")));
        let y2024 = l.report(Some("2024")).unwrap();
        assert_eq!(
            y2024.by_month.keys().collect::<Vec<_>>(),
            ["2024-02", "2024-03"]
        );
        assert_eq!(l.report(None).unwrap().total, m("818.00"));
    }

    #[test]
    fn validation_and_remove() {
        let mut l = Ledger::default();
        assert!(matches!(
            l.add(d("2024-01-01"), m("0"), "x", ""),
            Err(LedgerError::NonPositive)
        ));
        assert!(matches!(
            l.add(d("2024-01-01"), m("-1"), "x", ""),
            Err(LedgerError::NonPositive)
        ));
        assert!(matches!(
            l.add(d("2024-01-01"), m("1"), "  ", ""),
            Err(LedgerError::Category)
        ));
        let id = l.add(d("2024-01-01"), m("1"), "x", "").unwrap();
        assert_eq!(l.remove(id).unwrap().id, id);
        assert!(matches!(l.remove(id), Err(LedgerError::NotFound(_))));
    }

    #[test]
    fn overflow_is_an_error() {
        let mut l = Ledger::default();
        l.add(d("2024-01-01"), Money::from_cents(i64::MAX), "a", "")
            .unwrap();
        l.add(d("2024-01-02"), Money::from_cents(1), "a", "")
            .unwrap();
        assert!(matches!(
            l.report(None),
            Err(LedgerError::Money(MoneyError::Overflow))
        ));
    }

    #[test]
    fn corrupt_store_rejected() {
        let bad =
            r#"{"next_id":1,"expenses":[{"id":1,"date":"2024-02-30","amount":5,"category":"x"}]}"#;
        assert!(serde_json::from_str::<Ledger>(bad).is_err());
    }
}
