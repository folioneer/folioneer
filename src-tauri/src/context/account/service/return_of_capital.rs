//! A return of capital (ROC).

use super::recording_batch::RecordingPreview;
use super::{follow_and_check, save_account, AccountService};
use crate::context::account::domain::{Account, RecordingOp, ReturnOfCapitalTerms, Transaction};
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
        let tx = RecordingOp::ReturnOfCapital {
            asset_id,
            asset_currency: asset_currency.to_string(),
            terms,
        }
        .apply_to(&mut account)?;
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
        let (_, mut account, tx) = self
            .return_of_capital_corrected(account_id, tx_id, asset_currency, terms)
            .await?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// The return of capital as `correct_return_of_capital` would make it, with its refusals,
    /// and the account's transactions without and with the correction; nothing written
    /// (AGT-072, AGT-087).
    pub async fn preview_return_of_capital_correction(
        &self,
        account_id: &str,
        tx_id: &str,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<RecordingPreview, AccountError> {
        let (before, mut account, transaction) = self
            .return_of_capital_corrected(account_id, tx_id, asset_currency, terms)
            .await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(RecordingPreview {
            transaction,
            before,
            after: account.transactions,
        })
    }

    /// The account's transactions before the correction, the account with the return of
    /// capital corrected in memory, and it as corrected: what `correct_return_of_capital`
    /// saves and `preview_return_of_capital_correction` drops.
    async fn return_of_capital_corrected(
        &self,
        account_id: &str,
        tx_id: &str,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<(Vec<Transaction>, Account, Transaction), AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let before = account.transactions.clone();
        let tx = account
            .correct_return_of_capital(tx_id, asset_currency, terms)
            .map_err(to_holding_tx_error)?;
        Ok((before, account, tx))
    }
}
