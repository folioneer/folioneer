//! MKT-235 to MKT-238 — the split marks: the owner's marks on reported splits handled in an
//! account, kept, read and removed. A split mark records no split: recording one is the
//! account service's. Whether a split may be marked is the use case's, which reads the
//! asset's reported splits.

use super::domain::{SplitMark, SplitMarkRepository};
use super::error::AccountError;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::UnitOfWork;

/// The split marks of the portfolio's accounts (MKT-235).
pub struct SplitMarkService {
    marks: Box<dyn SplitMarkRepository>,
}

fn database(what: &str, e: anyhow::Error) -> AccountError {
    tracing::error!(target: BACKEND, write = what, err = ?e, "split marks: repository failure");
    AccountError::DatabaseError
}

impl SplitMarkService {
    /// The service over the split marks' storage.
    pub fn new(marks: Box<dyn SplitMarkRepository>) -> Self {
        Self { marks }
    }

    /// MKT-235 — the account's split marks.
    pub async fn of_account(&self, account_id: &str) -> Result<Vec<SplitMark>, AccountError> {
        self.marks
            .get_for_account(account_id)
            .await
            .map_err(|e| database("of_account", e))
    }

    /// MKT-235 — keeps the mark; one already kept stays as it is.
    pub async fn keep(&self, mark: &SplitMark) -> Result<(), AccountError> {
        self.marks
            .keep(mark)
            .await
            .map_err(|e| database("keep", e))?;
        tracing::info!(target: BACKEND, account_id = %mark.account_id(), asset_id = %mark.asset_id(), date = %mark.date(), "split mark kept");
        Ok(())
    }

    /// MKT-236 — removes the mark; whether one was kept.
    pub async fn remove(&self, mark: &SplitMark) -> Result<bool, AccountError> {
        let was_kept = self
            .marks
            .remove(mark)
            .await
            .map_err(|e| database("remove", e))?;
        tracing::info!(target: BACKEND, account_id = %mark.account_id(), asset_id = %mark.asset_id(), date = %mark.date(), was_kept, "split mark removed");
        Ok(was_kept)
    }

    /// ACC-006A — deletes every split mark of the account inside `unit`.
    pub async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<(), AccountError> {
        self.marks
            .delete_all_of_account_in(unit, account_id)
            .await
            .map_err(|e| database("delete_all_of_account_in", e))
    }
}

#[cfg(test)]
#[path = "split_mark_service_tests.rs"]
mod tests;
