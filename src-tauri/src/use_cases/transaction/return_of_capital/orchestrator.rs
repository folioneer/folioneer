use super::error::{ReturnOfCapitalError, ReturnOfCapitalTask};
use crate::context::account::{
    AccountError, AccountService, ReturnOfCapitalTerms, Transaction, TransactionType,
};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::shared::ensure_cash_asset;
use jiff::civil::Date;
use std::sync::Arc;

/// Records and corrects a return of capital: the cash credited, the holding's cost lowered.
pub struct ReturnOfCapitalUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl ReturnOfCapitalUseCase {
    /// Creates a new ReturnOfCapitalUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// ROC-010 / ROC-020 — records a return of capital of `asset_id`: `received_amount` in the
    /// asset's currency at `exchange_rate`, or in the account's at a rate of one. The account
    /// refuses an asset never held on its date or before it (ROC-011).
    pub async fn record_return_of_capital(
        &self,
        account_id: &str,
        asset_id: String,
        date: Date,
        received_amount: i64,
        exchange_rate: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, ReturnOfCapitalError> {
        let (asset_currency, exchange_rate) =
            self.payable(account_id, &asset_id, exchange_rate).await?;
        Ok(self
            .account_service
            .record_return_of_capital(
                account_id,
                asset_id,
                &asset_currency,
                ReturnOfCapitalTerms::new(date, received_amount, exchange_rate, note),
            )
            .await?)
    }

    /// ROC-030 — corrects a return of capital's date, total received, rate and note, checked
    /// as a recording is.
    pub async fn correct_return_of_capital(
        &self,
        account_id: &str,
        transaction_id: &str,
        date: Date,
        received_amount: i64,
        exchange_rate: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, ReturnOfCapitalError> {
        let stored = self
            .account_service
            .get_transaction_by_id(transaction_id)
            .await?
            .filter(|stored| stored.transaction_type == TransactionType::ReturnOfCapital)
            .ok_or(AccountError::TransactionNotFound)?;
        let (asset_currency, exchange_rate) = self
            .payable(account_id, &stored.asset_id, exchange_rate)
            .await?;
        Ok(self
            .account_service
            .correct_return_of_capital(
                account_id,
                transaction_id,
                &asset_currency,
                ReturnOfCapitalTerms::new(date, received_amount, exchange_rate, note),
            )
            .await?)
    }

    /// ROC-010 — the account is there and written to, its cash line seeded (CSH-010), the
    /// asset is there and no Cash Asset, and the rate `given` is the one a transaction between
    /// their currencies takes (TRX-014). Returns the asset's currency and the rate.
    async fn payable(
        &self,
        account_id: &str,
        asset_id: &str,
        given: Option<i64>,
    ) -> Result<(String, i64), ReturnOfCapitalError> {
        self.account_service.ensure_not_archived(account_id).await?;
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "return of capital: get_asset_by_id failed");
                AccountError::DatabaseError
            })?
            .ok_or(ReturnOfCapitalTask::AssetNotFound)?;
        if asset.class == AssetClass::Cash {
            return Err(ReturnOfCapitalTask::ReturnOfCapitalOnCashAsset.into());
        }
        let exchange_rate = account.exchange_rate_for(&asset.currency, given)?;
        ensure_cash_asset(&*self.asset_service, &account.currency)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, err = ?e, "return of capital: ensure_cash_asset failed");
                AccountError::DatabaseError
            })?;
        Ok((asset.currency, exchange_rate))
    }
}
