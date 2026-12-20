//! TRX-020 — the dates a transaction accepts.

use super::transaction::Transaction;
use crate::context::account::error::AccountError;
use chrono::NaiveDate;
use std::result::Result as StdResult;

impl Transaction {
    /// TRX-020 — date must be parseable, not in the future, not before 1900-01-01.
    pub fn validate_date(date: &str) -> StdResult<(), AccountError> {
        let parsed_date = crate::shared::domain::iso_date::parse_iso_date(date)
            .ok_or(AccountError::InvalidDate)?;
        let today = chrono::Local::now().date_naive();
        if parsed_date > today {
            return Err(AccountError::DateInFuture);
        }
        let min_date = NaiveDate::from_ymd_opt(1900, 1, 1).expect("hardcoded valid date");
        if parsed_date < min_date {
            return Err(AccountError::DateTooOld);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // TRX-020 — the first of January 1900 is the oldest date accepted.
    #[test]
    fn the_first_of_january_1900_is_the_oldest_date_accepted() {
        assert!(Transaction::validate_date("1900-01-01").is_ok());
        assert!(matches!(
            Transaction::validate_date("1899-12-31"),
            Err(AccountError::DateTooOld)
        ));
    }
}
