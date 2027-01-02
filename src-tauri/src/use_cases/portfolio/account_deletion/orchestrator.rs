use crate::context::account::{AccountError, AccountService, SplitMarkService, TransferToDelete};
use crate::context::fee_schedule::FeeScheduleService;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::TransactionManager;
use serde::Serialize;
use specta::Type;
use std::result::Result as StdResult;
use std::sync::Arc;

/// What an account's deletion would take, and what keeps it from being done (ACC-020).
#[derive(Debug, Default, Serialize, Type)]
pub struct AccountDeletionSummary {
    /// Number of active holdings (quantity > 0) in the account.
    pub holding_count: u32,
    /// Total number of transactions associated with the account.
    pub transaction_count: u32,
    /// Number of fee schedules, those not active included.
    pub fee_schedule_count: u32,
    /// The transfers to delete first, the oldest first (ACC-019B).
    pub transfers: Vec<TransferToDelete>,
}

/// An account's deletion: its summary (ACC-020) and the deletion itself, the account and
/// everything it holds in one unit of work (ACC-005, ADR-006).
pub struct AccountDeletionUseCase {
    account_service: Arc<AccountService>,
    transactions: Arc<dyn TransactionManager>,
    fee_schedules: Arc<FeeScheduleService>,
    /// The accounts' split marks (MKT-238). Optional; an account deleted without them loses its split marks by the table's cascade.
    split_marks: Option<Arc<SplitMarkService>>,
}

impl AccountDeletionUseCase {
    /// Creates a new AccountDeletionUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        transactions: Arc<dyn TransactionManager>,
        fee_schedules: Arc<FeeScheduleService>,
    ) -> Self {
        Self {
            account_service,
            transactions,
            fee_schedules,
            split_marks: None,
        }
    }

    /// The use case deleting the account's split marks with it (MKT-238).
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.split_marks = Some(split_marks);
        self
    }

    /// ACC-006A — deletes the account, its transactions, fee schedules,
    /// catch-up positions and split marks together: a failure midway leaves the account whole.
    /// An archived account is deleted as any other (ACC-061).
    pub async fn delete_account(&self, account_id: &str) -> StdResult<(), AccountError> {
        // An account that does not exist, or another profile's (PFL-051B): nothing to delete.
        if self.account_service.get_by_id(account_id).await?.is_none() {
            return Ok(());
        }
        // ACC-019B — asked before the unit of work, which holds the only connection that writes.
        self.account_service.ensure_no_transfer(account_id).await?;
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

    /// What deleting the account would take, and the transfers to delete first (ACC-020).
    pub async fn get_summary(
        &self,
        account_id: &str,
    ) -> StdResult<AccountDeletionSummary, AccountError> {
        // An account that does not exist, or another profile's (PFL-051B): nothing to take.
        if self.account_service.get_by_id(account_id).await?.is_none() {
            return Ok(AccountDeletionSummary::default());
        }
        let (holding_count, transaction_count) = self
            .account_service
            .get_deletion_summary(account_id)
            .await?;
        let fee_schedule_count = self
            .fee_schedules
            .count_of_account(account_id)
            .await
            // Its only failure here is the database's, already logged.
            .map_err(|_| AccountError::DatabaseError)?;
        Ok(AccountDeletionSummary {
            holding_count,
            transaction_count,
            fee_schedule_count,
            transfers: self.account_service.transfers_to_delete(account_id).await?,
        })
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
