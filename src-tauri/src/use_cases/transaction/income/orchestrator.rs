use super::error::{DividendError, DividendTask, InterestError, InterestTask};
use crate::context::account::EntryDate;
use crate::context::account::{
    Account, AccountError, AccountService, RecordingOp, RecordingPreview, Transaction,
};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::core::cash::system_cash_asset_id;
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::shared::{
    ensure_cash_asset, ensure_cash_for, ensure_held_asset, exchange_rate_for, holds, told,
    HeldAsset, Previewed,
};
use std::sync::Arc;

/// Records what a held asset pays: a dividend, credited to the cash, and interest, credited to
/// the holding or to the cash line.
pub struct IncomeUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl IncomeUseCase {
    /// Creates a new IncomeUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Records a cash Dividend attributed to the paying asset (DIV-023).
    ///
    /// Cross-BC guards (DIV-011): rejects if account is unknown, asset is unknown, asset
    /// was not held on the dividend's date or before it, or asset is a Cash Asset; a rate not
    /// given between two currencies (TRX-014), and one other than one within one (DIV-022A).
    /// Seeds the system Cash Asset (CSH-010) before delegating; the aggregate
    /// credits the Cash Holding by `total_amount = amount_micros × exchange_rate`
    /// (account currency), lazy-creating it if absent (CSH-012/CSH-050).
    /// The paying asset's holding quantity, average cost, and cost basis are
    /// unchanged (DIV-024). Does not create or modify any AssetPrice row (DIV-027).
    /// Returns `DividendError` — no `InsufficientCash` variant (credit-only).
    pub async fn record_dividend(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        amount_micros: i64,
        exchange_rate: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, DividendError> {
        let (account, exchange_rate) = self
            .ensure_payable(account_id, &asset_id, date, exchange_rate)
            .await?;

        // CSH-010 — ensure the system Cash Asset for the account's currency exists.
        ensure_cash_asset(&*self.asset_service, &account.currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "record_dividend: ensure_cash_asset failed");
                AccountError::DatabaseError
            })?;

        // Delegate the credit + persistence to the account BC; its `AccountError`
        // surfaces on the dividend wire as `DividendError::Account`.
        self.account_service
            .record_dividend(
                account_id,
                asset_id,
                date,
                amount_micros,
                exchange_rate,
                note,
            )
            .await
            .map_err(DividendError::Account)
    }

    /// AGT-072 — what recording a dividend would do, nothing written, with its checks.
    pub async fn preview_dividend(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        amount: i64,
        exchange_rate: Option<i64>,
        note: Option<String>,
    ) -> Result<RecordingPreview, DividendError> {
        let (_, exchange_rate) = self
            .ensure_payable(account_id, &asset_id, date, exchange_rate)
            .await?;
        let op = RecordingOp::Dividend {
            asset_id,
            date,
            amount,
            exchange_rate,
            note,
        };
        self.account_service
            .preview_recording(account_id, op)
            .await
            .map_err(DividendError::Account)
    }

    /// Records an Interest credit on a held asset or the account's cash line
    /// (INT-011/023).
    ///
    /// Cross-BC guards (INT-011/012): rejects if the account is unknown or the
    /// asset is unknown. A Cash-class asset is always a valid target — the
    /// eligibility and held checks are skipped for it (INT-023, the cash line
    /// is interest-bearing); a non-cash asset must be `interest_bearing`
    /// (INT-012) and currently held (quantity > 0).
    /// The credit has no external cash leg (no `ensure_cash_asset` — the cash
    /// line only exists once a deposit created it) and never touches an
    /// `AssetPrice` row. Returns `InterestError`.
    pub async fn record_interest(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: Option<i64>,
        quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, InterestError> {
        self.account_service.ensure_not_archived(account_id).await?;
        // INT-011 — account must exist (checked before any asset work).
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;

        // INT-011 — asset must exist.
        let asset = self
            .asset_service
            .get_asset_by_id(&asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "record_interest: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        let asset = match asset {
            None => return Err(InterestTask::AssetNotFound.into()),
            Some(a) => a,
        };

        // INT-012 — a non-cash asset must be interest-bearing;
        // INT-011 — a non-cash asset must be currently held (quantity > 0);
        // INT-023 — the account's Cash Asset is always a valid target, so both
        // checks are skipped for a Cash-class asset.
        if asset.class != AssetClass::Cash {
            if !asset.interest_bearing {
                return Err(InterestTask::InterestNotEligible.into());
            }
            if !holds(&self.account_service, account_id, &asset_id).await? {
                return Err(InterestTask::AssetNotHeld.into());
            }
        }

        // Delegate to the account BC; its `AccountError` surfaces on the
        // interest wire as `InterestError::Account`.
        self.account_service
            .record_interest(
                account_id,
                asset_id,
                date,
                percent_micros,
                quantity_micros,
                note,
            )
            .await
            .map_err(InterestError::Account)
    }

    /// INT-023 — the account's cash line, there to be credited: its asset's id.
    pub(super) async fn cash_line(
        &self,
        account_id: &str,
        currency: &str,
    ) -> Result<String, AccountError> {
        ensure_cash_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            "record_interest",
        )
        .await?;
        Ok(system_cash_asset_id(currency))
    }

    /// DIV-011 — the account exists, the paying asset exists, is not the cash line and was
    /// held on the dividend's date or before it. The rate is judged before what is held
    /// (TRX-014, DIV-022A). The account and the rate are returned.
    async fn ensure_payable(
        &self,
        account_id: &str,
        asset_id: &str,
        date: EntryDate,
        given: Option<i64>,
    ) -> Result<(Account, i64), DividendError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let exchange_rate = exchange_rate_for(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
            given,
        )
        .await?;
        let account = ensure_held_asset(
            &self.account_service,
            &*self.asset_service,
            account_id,
            asset_id,
            Some(date.date()),
        )
        .await
        .map_err(|refused| -> DividendError {
            match refused {
                HeldAsset::Refused(error) => error.into(),
                HeldAsset::NotFound => DividendTask::AssetNotFound.into(),
                HeldAsset::Cash => DividendTask::DividendOnCashAsset.into(),
                HeldAsset::NotHeld => DividendTask::AssetNotHeld.into(),
            }
        })?;
        Ok((account, exchange_rate))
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
