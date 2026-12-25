//! A return of capital (ROC).

use super::{save_account, AccountService};
use crate::context::account::domain::{ReturnOfCapitalTerms, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a return of capital of an asset in `asset_currency` (ROC-020): the cash
    /// credited, the holding's cost lowered, what goes beyond cost realized.
    pub async fn record_return_of_capital(
        &self,
        account_id: &str,
        asset_id: String,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, amount = terms.received_amount, "record_return_of_capital");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = account
            .record_return_of_capital(asset_id, asset_currency, terms)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Corrects a return of capital's date, total received, rate and note (ROC-030), the
    /// holding replayed.
    pub async fn correct_return_of_capital(
        &self,
        account_id: &str,
        tx_id: &str,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, tx_id = %tx_id, "correct_return_of_capital");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = account
            .correct_return_of_capital(tx_id, asset_currency, terms)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }
}
