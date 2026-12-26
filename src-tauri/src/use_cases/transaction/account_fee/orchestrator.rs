use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, RecordingOp, RecordingPreview, Transaction,
};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::shared::{ensure_account, told, Previewed};
use std::sync::Arc;

/// Records an Account Fee: the Cash Asset kept in the asset context, the transaction placed in
/// the account context.
pub struct AccountFeeUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl AccountFeeUseCase {
    /// Creates a new AccountFeeUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// AFE-010 / AFE-020 — records an Account Fee of `amount` (micro-units) on `date`,
    /// refused as a withdrawal is.
    pub async fn record_account_fee(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        account.ensure_not_archived()?;
        // CSH-010 — the Cash Asset of the account's currency exists in the catalog.
        self.asset_service
            .seed_cash_asset(&account.currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "record_account_fee: seed_cash_asset failed");
                AccountError::DatabaseError
            })?;
        self.account_service
            .record_account_fee(account_id, date, amount, note)
            .await
    }

    /// AGT-072 — what recording an Account Fee would do, nothing written.
    pub async fn preview_account_fee(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<RecordingPreview, AccountError> {
        ensure_account(&self.account_service, account_id).await?;
        self.account_service
            .preview_recording(account_id, RecordingOp::AccountFee { date, amount, note })
            .await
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
