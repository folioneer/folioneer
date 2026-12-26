//! TRX-020 — the dates a transaction accepts.

use super::transaction::Transaction;
use crate::context::account::error::AccountError;
use crate::shared::domain::iso_date::parse_iso_date;
use jiff::civil::{self, Date};
use std::result::Result as StdResult;

/// A date given from outside, read once as it enters: `InvalidDate` unless it is written
/// `YYYY-MM-DD` (TRX-020).
pub fn date_entered(text: &str) -> StdResult<Date, AccountError> {
    parse_iso_date(text).ok_or(AccountError::InvalidDate)
}

/// A transaction's date as it is entered, with the day it is entered on: what TRX-020 judges,
/// the core reading no clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryDate {
    date: Date,
    today: Date,
}

impl EntryDate {
    /// `date`, entered on `today`.
    pub fn new(date: Date, today: Date) -> Self {
        Self { date, today }
    }

    /// `date`, entered on the day itself.
    pub fn on_the_day(date: Date) -> Self {
        Self::new(date, date)
    }

    /// The date entered, not judged yet.
    pub fn date(self) -> Date {
        self.date
    }
}

impl std::fmt::Display for EntryDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.date.fmt(f)
    }
}

impl Transaction {
    /// TRX-020 — the date is not after the day it is entered on, and not before 1900-01-01.
    pub fn validate_date(entered: EntryDate) -> StdResult<Date, AccountError> {
        if entered.date > entered.today {
            return Err(AccountError::DateInFuture);
        }
        if entered.date < civil::date(1900, 1, 1) {
            return Err(AccountError::DateTooOld);
        }
        Ok(entered.date)
    }
}

/// A date of a test, written `YYYY-MM-DD`, entered on the day itself.
#[cfg(test)]
pub fn entered(text: &str) -> EntryDate {
    EntryDate::on_the_day(crate::shared::domain::iso_date::day(text))
}

/// A date of a test, written `YYYY-MM-DD`, entered the day before it: one TRX-020 refuses.
#[cfg(test)]
pub fn entered_the_day_before(text: &str) -> EntryDate {
    let date = crate::shared::domain::iso_date::day(text);
    EntryDate::new(date, date.yesterday().expect("a day before"))
}

#[cfg(test)]
#[path = "transaction_date_tests.rs"]
mod tests;
