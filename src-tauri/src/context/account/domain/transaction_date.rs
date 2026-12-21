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

impl Transaction {
    /// TRX-020 — the date is not in the future and not before 1900-01-01.
    pub fn validate_date(date: Date) -> StdResult<(), AccountError> {
        if date > crate::shared::domain::iso_date::today() {
            return Err(AccountError::DateInFuture);
        }
        if date < civil::date(1900, 1, 1) {
            return Err(AccountError::DateTooOld);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "transaction_date_tests.rs"]
mod tests;
