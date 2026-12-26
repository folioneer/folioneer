//! A purchase, a sale and an opening balance (TRX, SEL).

use super::recording_batch::RecordingPreview;
use super::{follow_and_check, save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{Account, RecordingOp, TradeOp, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a purchase of an asset into the account (TRX-020, TRX-026, TRX-060).
    ///
    /// Loads the Account aggregate, delegates to `Account::buy_holding`, saves
    /// atomically. Returns a typed `AccountError` — same composite as
    /// the cash methods, since cash deposit/withdrawal and asset buy/sell are
    /// all kinds of holding transaction.
    #[allow(clippy::too_many_arguments)]
    pub async fn buy_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "buy_holding");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Buy(TradeOp {
            asset_id,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
        })
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Records a sale of an asset from the account (SEL-012, SEL-021, SEL-023, SEL-024, SEL-050).
    ///
    /// Loads the Account aggregate, delegates to `Account::sell_holding`, saves atomically.
    #[allow(clippy::too_many_arguments)]
    pub async fn sell_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        unit_price: i64,
        exchange_rate: i64,
        fees: i64,
        total_amount: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "sell_holding");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Sell(TradeOp {
            asset_id,
            date,
            quantity,
            unit_price,
            exchange_rate,
            fees,
            total_amount,
            note,
        })
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Seeds a holding directly from a quantity and total cost (TRX-042, TRX-047).
    ///
    /// Asset existence and archived-status checks are the caller's responsibility
    /// (handled by `TradeUseCase::open_holding` — TRX-050, TRX-056).
    pub async fn open_holding(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        total_cost: i64,
        exchange_rate: i64,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "open_holding");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = apply_opening(
            &mut account,
            asset_id,
            date,
            quantity,
            total_cost,
            exchange_rate,
        )?;
        // TRF-025 — a backdated opening balance re-costs the transfers out it precedes.
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// AGT-072 — what recording an opening balance would make of the account, nothing
    /// written: `open_holding` applied in memory, with its refusals.
    pub async fn preview_opening(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        total_cost: i64,
        exchange_rate: i64,
    ) -> Result<RecordingPreview, AccountError> {
        let mut account = self.loaded_to_write(account_id).await?;
        let before = account.transactions.clone();
        let transaction = apply_opening(
            &mut account,
            asset_id,
            date,
            quantity,
            total_cost,
            exchange_rate,
        )?;
        follow_and_check(&*self.account_repo, &mut [&mut account]).await?;
        Ok(RecordingPreview {
            transaction,
            before,
            after: account.transactions.clone(),
        })
    }
}

/// An opening balance applied to `account` in memory (TRX-042, AGT-072).
fn apply_opening(
    account: &mut Account,
    asset_id: String,
    date: EntryDate,
    quantity: i64,
    total_cost: i64,
    exchange_rate: i64,
) -> Result<Transaction, AccountError> {
    account
        .open_holding(asset_id, date, quantity, total_cost, exchange_rate)
        .map_err(to_holding_tx_error)
        .cloned()
}

#[cfg(test)]
#[path = "trade_tests.rs"]
mod tests;
