//! A write-off (WOF).

use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{RecordingOp, Transaction, WriteOffReason};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a write-off of a held asset (WOF-010/020/021): the quantity leaves at its
    /// cost, no cash moves, its realized P&L is the cost taken out, negated.
    pub async fn record_write_off(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, quantity = quantity, reason = %reason, "record_write_off");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::WriteOff {
            asset_id,
            date,
            quantity,
            reason,
            note,
        }
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Corrects a write-off's date, quantity, reason and note (WOF-030), the holding replayed.
    pub async fn correct_write_off(
        &self,
        account_id: &str,
        tx_id: &str,
        date: EntryDate,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, tx_id = %tx_id, reason = %reason, "correct_write_off");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = account
            .correct_write_off(tx_id, date, quantity, reason, note)
            .map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }
}
