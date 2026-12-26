//! A return of capital, and the correction of what an asset pays: a return of capital or a
//! dividend (ROC, DIV-040).

use super::recording_batch::RecordingPreview;
use super::{follow_and_check, save_account, AccountService};
use crate::context::account::domain::{Account, PaymentTerms, RecordingOp, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a return of capital of an asset (ROC-020): the cash credited, the holding's cost lowered, what goes beyond cost realized.
    pub async fn record_return_of_capital(
        &self,
        account_id: &str,
        asset_id: String,
        terms: PaymentTerms,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, amount = terms.amount, "record_return_of_capital");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::ReturnOfCapital { asset_id, terms }.apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Corrects the date, the amount, its currency, its rate and the note of a dividend or of a
    /// return of capital (DIV-040, ROC-030), what they touch replayed.
    pub async fn correct_payment(
        &self,
        account_id: &str,
        tx_id: &str,
        terms: PaymentTerms,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, tx_id = %tx_id, "correct_payment");
        let (_, mut account, tx) = self.payment_corrected(account_id, tx_id, terms).await?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// The dividend or the return of capital as `correct_payment` would make it, with its refusals,
    /// and the account's transactions without and with the correction; nothing written
    /// (AGT-072, AGT-087).
    pub async fn preview_payment_correction(
        &self,
        account_id: &str,
        tx_id: &str,
        terms: PaymentTerms,
    ) -> Result<RecordingPreview, AccountError> {
        let (before, mut account, transaction) =
            self.payment_corrected(account_id, tx_id, terms).await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(RecordingPreview {
            transaction,
            before,
            after: account.transactions,
        })
    }

    /// The account's transactions before the correction, the account with the payment
    /// corrected in memory, and it as corrected: what `correct_payment`
    /// saves and `preview_payment_correction` drops.
    async fn payment_corrected(
        &self,
        account_id: &str,
        tx_id: &str,
        terms: PaymentTerms,
    ) -> Result<(Vec<Transaction>, Account, Transaction), AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let before = account.transactions.clone();
        let tx = account
            .correct_payment(tx_id, terms)
            .map_err(to_holding_tx_error)?;
        Ok((before, account, tx))
    }
}
