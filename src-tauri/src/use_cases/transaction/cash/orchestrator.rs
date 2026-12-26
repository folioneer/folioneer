//! The cash of an account, moved in and out (CSH-022, CSH-032): a deposit and a withdrawal,
//! recorded from the window, by name for the agent and the command line, and previewed.

use crate::context::account::EntryDate;
use std::sync::Arc;

use crate::context::account::{
    AccountError, AccountService, RecordingOp, RecordingPreview, Transaction,
};
use crate::context::asset::AssetServiceContract;
use crate::use_cases::transaction::shared::{ensure_account, ensure_cash_for, told, Previewed};

/// CSH-022 / CSH-032 — records and previews the cash an account receives or gives.
pub struct CashUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl CashUseCase {
    /// Creates a new CashUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Records a Deposit into an account (CSH-022).
    /// Seeds the system Cash Asset (CSH-010) before delegating; the aggregate
    /// lazy-creates the Cash Holding (CSH-012) and persists the Transaction.
    /// Returns a typed `AccountError`: in-account and cross-BC asset-seed
    /// failures both surface as `AccountError` (see `ensure_cash_for`).
    pub async fn record_deposit(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        ensure_cash_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            "record_deposit",
        )
        .await?;
        self.account_service
            .record_deposit(account_id, date, amount, note)
            .await
    }

    /// Records a Withdrawal from an account (CSH-032).
    /// Raises InsufficientCash (CSH-080) when the cash does not cover it on its date or
    /// leaves a later day short (CSH-031).
    pub async fn record_withdrawal(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        ensure_cash_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            "record_withdrawal",
        )
        .await?;
        self.account_service
            .record_withdrawal(account_id, date, amount, note)
            .await
    }

    /// AGT-072 — what recording a deposit or a withdrawal would do, nothing written: the
    /// account must exist, as `ensure_cash_for` requires before seeding the cash line.
    pub async fn preview_cash(
        &self,
        account_id: &str,
        op: RecordingOp,
    ) -> Result<RecordingPreview, AccountError> {
        ensure_account(&self.account_service, account_id).await?;
        self.account_service.preview_recording(account_id, op).await
    }

    /// AGT-072 — `previewed` as it is told: the account on the evening of `date`, without the
    /// recording and with it.
    pub(super) async fn told(
        &self,
        previewed: RecordingPreview,
        account_name: String,
        currency: String,
        date: EntryDate,
    ) -> Result<Previewed, AccountError> {
        told(
            &self.account_service,
            &*self.asset_service,
            previewed,
            account_name,
            currency,
            date.date(),
        )
        .await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
