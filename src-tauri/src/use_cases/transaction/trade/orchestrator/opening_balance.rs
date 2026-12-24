//! An opening balance: checked as it is entered, recorded, and previewed (TRX-042 to TRX-066).

use jiff::civil::Date;

use super::TradeUseCase;
use crate::context::account::{
    date_entered, Account, AccountError, RecordingPreview, Transaction, RATE_OF_ONE,
};
use crate::context::asset::AssetClass;
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::shared::{
    exchange_rate_for, TransactionDraftError, TransactionDraftTask,
};
use crate::use_cases::transaction::trade::error::{OpenHoldingError, OpenHoldingTask};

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
    /// Exchange rate from the asset's currency to the account's, in micros; `None` until
    /// entered between two currencies, and in the account's currency.
    pub exchange_rate: Option<i64>,
}

/// What the user should know about an opening balance that can be recorded (TRX-066).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct OpeningBalancePreview {
    /// TRX-065 — the total cost is 0: the form and the command line warn, never block.
    pub zero_cost: bool,
}

impl TradeUseCase {
    /// Checks an opening balance draft without writing anything (TRX-066): the first
    /// problem, or what the user should know about a draft that can be recorded.
    pub async fn validate_opening_balance_draft(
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
        let rate = self
            .rate_after_figures(
                &draft.account_id,
                &draft.asset_id,
                draft.quantity,
                total_cost,
                draft.exchange_rate,
            )
            .await?;
        let notice = Account::preview_opening_balance(
            &draft.asset_id,
            date_entered(&draft.date)?,
            draft.quantity,
            total_cost,
            rate,
        )?;
        Ok(OpeningBalancePreview {
            zero_cost: notice.zero_cost,
        })
    }

    /// TRX-014 / TRX-015 / TRX-066 — the rate an opening balance is recorded at: one not given
    /// is refused before the figures, one refused comes after them.
    async fn rate_after_figures(
        &self,
        account_id: &str,
        asset_id: &str,
        quantity: i64,
        total_cost: i64,
        given: Option<i64>,
    ) -> Result<i64, AccountError> {
        let rate = exchange_rate_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
            given,
        )
        .await;
        if let Err(missing @ AccountError::ExchangeRateMissing { .. }) = rate {
            return Err(missing);
        }
        let entered = given.unwrap_or(RATE_OF_ONE);
        Account::ensure_opening_figures(asset_id, quantity, total_cost, entered)?;
        rate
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
        exchange_rate: Option<i64>,
    ) -> Result<Transaction, OpenHoldingError> {
        let exchange_rate = self
            .opening_rate(account_id, &asset_id, quantity, total_cost, exchange_rate)
            .await?;
        Ok(self
            .account_service
            .open_holding(
                account_id,
                asset_id,
                date,
                quantity,
                total_cost,
                exchange_rate,
            )
            .await?)
    }

    /// TRX-050 / TRX-056 / CSH-061 — the asset an opening balance seeds exists, is not
    /// archived and is not the cash line; TRX-014 / TRX-015 — the rate it is recorded at.
    async fn opening_rate(
        &self,
        account_id: &str,
        asset_id: &str,
        quantity: i64,
        total_cost: i64,
        given: Option<i64>,
    ) -> Result<i64, OpenHoldingError> {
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
            Some(_) => Ok(self
                .rate_after_figures(account_id, asset_id, quantity, total_cost, given)
                .await?),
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
        exchange_rate: Option<i64>,
    ) -> Result<RecordingPreview, OpenHoldingError> {
        let exchange_rate = self
            .opening_rate(account_id, &asset_id, quantity, total_cost, exchange_rate)
            .await?;
        Ok(self
            .account_service
            .preview_opening(
                account_id,
                asset_id,
                date,
                quantity,
                total_cost,
                exchange_rate,
            )
            .await?)
    }
}
