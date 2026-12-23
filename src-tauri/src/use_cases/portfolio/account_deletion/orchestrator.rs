use crate::context::account::{AccountError, AccountService, HoldingNoteService, SplitMarkService};
use crate::context::fee_schedule::FeeScheduleService;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::TransactionManager;
use serde::Serialize;
use specta::Type;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Pre-deletion counts for an account (ACC-020).
#[derive(Debug, Serialize, Type)]
pub struct AccountDeletionSummary {
    /// Number of active holdings (quantity > 0) in the account.
    pub holding_count: u32,
    /// Total number of transactions associated with the account.
    pub transaction_count: u32,
}

/// An account's deletion: its summary (ACC-020) and the deletion itself, the account and
/// everything it holds in one unit of work (ACC-005, ADR-006).
pub struct AccountDeletionUseCase {
    account_service: Arc<AccountService>,
    transactions: Arc<dyn TransactionManager>,
    fee_schedules: Arc<FeeScheduleService>,
    holding_notes: Arc<HoldingNoteService>,
    /// The accounts' split marks (MKT-238). Optional; an account deleted without them loses its split marks by the table's cascade.
    split_marks: Option<Arc<SplitMarkService>>,
}

impl AccountDeletionUseCase {
    /// Creates a new AccountDeletionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        transactions: Arc<dyn TransactionManager>,
        fee_schedules: Arc<FeeScheduleService>,
        holding_notes: Arc<HoldingNoteService>,
    ) -> Self {
        Self {
            account_service,
            transactions,
            fee_schedules,
            holding_notes,
            split_marks: None,
        }
    }

    /// The use case deleting the account's split marks with it (MKT-238).
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.split_marks = Some(split_marks);
        self
    }

    /// ACC-006A — deletes the account, its transactions, holding notes, fee schedules,
    /// catch-up positions and split marks together: a failure midway leaves the account whole.
    pub async fn delete_account(&self, account_id: &str) -> StdResult<(), AccountError> {
        // ACC-061 — asked before the unit of work, which holds the only connection that writes.
        self.account_service.ensure_not_archived(account_id).await?;
        // An account that does not exist, or another profile's (PFL-051B): nothing to delete.
        if self.account_service.get_by_id(account_id).await?.is_none() {
            return Ok(());
        }
        let mut unit = self.transactions.begin().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_account: unit of work not begun");
            AccountError::DatabaseError
        })?;
        if let Some(split_marks) = self.split_marks.as_deref() {
            split_marks
                .delete_all_of_account_in(&mut unit, account_id)
                .await?;
        }
        self.fee_schedules
            .delete_all_of_account_in(&mut unit, account_id)
            .await
            // Its only failure here is the database's, already logged.
            .map_err(|_| AccountError::DatabaseError)?;
        self.holding_notes
            .delete_all_of_account_in(&mut unit, account_id)
            .await?;
        self.account_service
            .delete_in(&mut unit, account_id)
            .await?;
        unit.commit().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "delete_account: unit of work not committed");
            AccountError::DatabaseError
        })?;
        self.account_service.notify_account_updated();
        Ok(())
    }

    /// Returns holding and transaction counts for the given account (ACC-020).
    pub async fn get_summary(
        &self,
        account_id: &str,
    ) -> StdResult<AccountDeletionSummary, AccountError> {
        let (holding_count, transaction_count) = self
            .account_service
            .get_deletion_summary(account_id)
            .await?;
        Ok(AccountDeletionSummary {
            holding_count,
            transaction_count,
        })
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
