//! A recorded transaction corrected or removed (TRX-031, TRX-034).

use super::recording_batch::RecordingPreview;
use super::{follow_and_check, save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{Account, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Corrects an existing transaction and recalculates the affected holding
    /// (TRX-031, SEL-031, TRX-061, SEL-051).
    ///
    /// Loads the Account aggregate, delegates to `Account::correct_transaction`, saves atomically.
    #[allow(clippy::too_many_arguments)]
    pub async fn correct_transaction(
        &self,
        account_id: &str,
        tx_id: &str,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, tx_id = %tx_id, "correct_transaction");
        let (_, mut account, tx) = self
            .corrected(
                account_id,
                tx_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// The transaction as `correct_transaction` would make it, with its refusals, and the
    /// account's transactions without and with the correction; nothing written: the
    /// corrected account is dropped (AGT-072, AGT-087).
    #[allow(clippy::too_many_arguments)]
    pub async fn preview_correction(
        &self,
        account_id: &str,
        tx_id: &str,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<RecordingPreview, AccountError> {
        let (before, mut account, transaction) = self
            .corrected(
                account_id,
                tx_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .await?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(RecordingPreview {
            transaction,
            before,
            after: account.transactions,
        })
    }

    /// The account's transactions before the correction, the account with the transaction
    /// corrected in memory, and the transaction as corrected: what `correct_transaction`
    /// saves and `preview_correction` drops.
    #[allow(clippy::too_many_arguments)]
    async fn corrected(
        &self,
        account_id: &str,
        tx_id: &str,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<(Vec<Transaction>, Account, Transaction), AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let before = account.transactions.clone();
        let tx = account
            .correct_transaction(
                tx_id,
                date,
                quantity,
                unit_price,
                exchange_rate,
                fees,
                total_amount,
                note,
            )
            .map_err(to_holding_tx_error)?
            .clone();
        Ok((before, account, tx))
    }

    /// Deletes a transaction and recalculates (or removes) the associated holding (TRX-034).
    ///
    /// Loads the Account aggregate, delegates to `Account::cancel_transaction`, saves atomically.
    pub async fn cancel_transaction(
        &self,
        account_id: &str,
        tx_id: &str,
    ) -> Result<(), AccountError> {
        info!(target: BACKEND, account_id = %account_id, tx_id = %tx_id, "cancel_transaction");
        let mut account = self.loaded(account_id).await?;
        // TRF-040 — a part of a transfer is removed with the whole transfer.
        if let Some(transfer_id) = account
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .and_then(|t| t.transfer_id.clone())
        {
            return self.cancel_transfer(&transfer_id).await;
        }
        account.ensure_not_archived()?;
        // SHX-040 — a part of a share exchange is removed with the whole exchange.
        if let Some(share_exchange_id) = account
            .transactions
            .iter()
            .find(|t| t.id == tx_id)
            .and_then(|t| t.share_exchange_id.clone())
        {
            return self.cancel_share_exchange(&share_exchange_id).await;
        }
        account
            .cancel_transaction(tx_id)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(())
    }

    /// AGT-080 — whether `cancel_transaction` would remove `tx_id`, a part of no transfer and
    /// of no share exchange: refused as it refuses, nothing written.
    pub async fn check_cancellation(
        &self,
        account_id: &str,
        tx_id: &str,
    ) -> Result<(), AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        account
            .cancel_transaction(tx_id)
            .map_err(to_holding_tx_error)?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "correction_tests.rs"]
mod tests;
