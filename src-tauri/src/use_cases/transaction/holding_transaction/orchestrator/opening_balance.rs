//! An opening balance: checked as it is entered, recorded, and previewed (TRX-042 to TRX-066).

use jiff::civil::Date;

use super::HoldingTransactionUseCase;
use crate::context::account::{date_entered, Account, AccountError, RecordingPreview, Transaction};
use crate::context::asset::AssetClass;
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::holding_transaction::error::{
    OpenHoldingError, OpenHoldingTask, TransactionDraftError, TransactionDraftTask,
};

/// An opening balance as the user is still entering it (TRX-066). Empty strings are fields
/// not filled yet, and so is a total cost of `None`: a typed 0 is a figure (TRX-045).
#[derive(Debug, Clone)]
pub struct OpeningBalanceDraft {
    /// The account, empty until chosen.
    pub account_id: String,
    /// The asset, empty until chosen.
    pub asset_id: String,
    /// ISO date, empty until entered.
    pub date: String,
    /// Quantity, in micros.
    pub quantity: i64,
    /// Total cost in account currency, in micros; `None` until entered.
    pub total_cost: Option<i64>,
}

/// What the user should know about an opening balance that can be recorded (TRX-066).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct OpeningBalancePreview {
    /// TRX-065 — the total cost is 0: the form and the command line warn, never block.
    pub zero_cost: bool,
}

impl HoldingTransactionUseCase {
    /// Checks an opening balance draft without writing anything (TRX-066): the first
    /// problem, or what the user should know about a draft that can be recorded.
    pub fn validate_opening_balance_draft(
        &self,
        draft: &OpeningBalanceDraft,
    ) -> Result<OpeningBalancePreview, TransactionDraftError> {
        let missing = |value: &str| value.trim().is_empty();
        if missing(&draft.account_id) {
            return Err(TransactionDraftTask::AccountMissing.into());
        }
        if missing(&draft.asset_id) {
            return Err(TransactionDraftTask::AssetMissing.into());
        }
        if missing(&draft.date) {
            return Err(TransactionDraftTask::DateMissing.into());
        }
        let Some(total_cost) = draft.total_cost else {
            return Err(TransactionDraftTask::TotalCostMissing.into());
        };
        let notice = Account::preview_opening_balance(
            &draft.asset_id,
            date_entered(&draft.date)?,
            draft.quantity,
            total_cost,
        )?;
        Ok(OpeningBalancePreview {
            zero_cost: notice.zero_cost,
        })
    }

    /// Seeds a holding from a known quantity and total cost (TRX-042).
    ///
    /// Cross-BC guard: rejects the request if the asset does not exist
    /// (TRX-056), is archived (TRX-050), or is a system Cash Asset (CSH-061).
    /// Delegates the account-side write to `AccountService::open_holding`.
    /// Returns the typed `OpenHoldingError` composite. Asset-side repo failures
    /// from `get_asset_by_id` are translated to `AccountError::DatabaseError`
    /// (matching the `ensure_cash_for` precedent) so the FE wire surface carries a
    /// single `{ code: "DatabaseError" }` shape rather than two indistinguishable arms.
    pub async fn open_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: Date,
        quantity: i64,
        total_cost: i64,
    ) -> Result<Transaction, OpenHoldingError> {
        self.ensure_openable(account_id, &asset_id).await?;
        Ok(self
            .account_service
            .open_holding(account_id, asset_id, date, quantity, total_cost)
            .await?)
    }

    /// TRX-050 / TRX-056 / CSH-061 — the asset an opening balance seeds exists, is not
    /// archived and is not the cash line.
    async fn ensure_openable(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), OpenHoldingError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "open_holding: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(OpenHoldingTask::AssetNotFound.into()),
            Some(a) if a.is_archived => Err(OpenHoldingTask::ArchivedAsset.into()),
            // CSH-061 — Cash Assets cannot be seeded via OpeningBalance; user records
            // initial cash via `record_deposit` instead.
            Some(a) if a.class == AssetClass::Cash => {
                Err(OpenHoldingTask::OpeningBalanceOnCashAsset.into())
            }
            Some(_) => Ok(()),
        }
    }

    /// AGT-072 — what recording an opening balance would do, nothing written: the same
    /// checks, then the account's recording in memory.
    pub async fn preview_opening(
        &self,
        account_id: &str,
        asset_id: String,
        date: Date,
        quantity: i64,
        total_cost: i64,
    ) -> Result<RecordingPreview, OpenHoldingError> {
        self.ensure_openable(account_id, &asset_id).await?;
        Ok(self
            .account_service
            .preview_opening(account_id, asset_id, date, quantity, total_cost)
            .await?)
    }
}
