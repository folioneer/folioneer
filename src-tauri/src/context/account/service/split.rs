//! A stock split (SPL).

use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{RecordingOp, StockSplitPosition, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a stock split on a held asset (SPL-010/020).
    ///
    /// The micro-scaled factor rescales the position at the split date; the
    /// cost basis is preserved and no money moves. Rejects splits on the cash
    /// line, on closed positions, and rescales that collapse the position
    /// (SPL-011/012/021).
    pub async fn record_split(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        factor: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, factor = factor, "record_split");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Split {
            asset_id,
            date,
            factor,
            note,
        }
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// SPL-062 — what a split of `factor` on `date` would make of the (account, asset)
    /// position, or the refusal recording it would give. Loads the account as recording
    /// does; saves nothing.
    pub async fn preview_split(
        &self,
        account_id: &str,
        asset_id: &str,
        date: EntryDate,
        factor: i64,
    ) -> Result<StockSplitPosition, AccountError> {
        self.loaded(account_id)
            .await?
            .preview_split(asset_id, date, factor)
            .map_err(to_holding_tx_error)
    }
}

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
