//! A dividend, free shares and an interest (DIV, FSD, INT).

use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{InterestAmount, RecordingOp, Transaction};
use crate::context::account::error::{to_holding_tx_error, AccountError};
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a cash Dividend attributed to a held paying asset (DIV-023).
    ///
    /// Application-layer composition: loads the Account, builds the Transaction
    /// via `Transaction::new_dividend` (DIV-021/022 enforced by the factory),
    /// applies it via `Account::apply_dividend` (credit-only; no InsufficientCash),
    /// then saves atomically. Returns a typed `AccountError`.
    pub async fn record_dividend(
        &self,
        account_id: &str,
        paying_asset_id: String,
        date: EntryDate,
        amount_micros: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %paying_asset_id, amount = amount_micros, "record_dividend");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Dividend {
            asset_id: paying_asset_id,
            date,
            amount: amount_micros,
            exchange_rate,
            note,
        }
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Records a FreeShares distribution attributed to a held distributing asset
    /// (FSD-022).
    ///
    /// Application-layer composition: loads the Account, builds the Transaction
    /// via `Transaction::free_shares` (FSD-021 enforced by the factory), applies
    /// it via `Account::apply_free_shares` (holding quantity rises at zero cost,
    /// no cash leg), then saves atomically. Returns a typed
    /// `AccountError`.
    pub async fn record_free_shares(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, quantity = quantity, "record_free_shares");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::FreeShares {
            asset_id,
            date,
            quantity,
            note,
        }
        .apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Records an Interest credit on a held asset or the account's cash line
    /// (INT-021/022/023/024).
    ///
    /// Exactly one of `percent_micros` / `quantity_micros` must be provided
    /// (INT-021). Percent mode: the credited quantity is
    /// `floor(holding_qty_as_of(date) × percent_micros / 100_000_000)` (INT-022);
    /// a computed credit of 0 (empty holding or rate too small) is rejected as
    /// `QuantityNotPositive` by the `Transaction::interest` factory. Cost basis
    /// is unchanged (VWAP dilutes — INT-024); on the Cash Asset the credit goes
    /// through the cash replay (INT-023). Not gated by the account's
    /// `management_fees_enabled` parameter (INT-050).
    pub async fn record_interest(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: Option<i64>,
        quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, percent_micros = percent_micros, quantity_micros = quantity_micros, "record_interest");
        let amount = InterestAmount::entered(percent_micros, quantity_micros)?;
        let mut account = self.loaded_to_write(account_id).await?;
        let credited = account.interest_credited(&asset_id, date.date(), amount);
        let tx = Transaction::interest(account.id.clone(), asset_id, date, credited, note)?;
        let tx = account.apply_interest(tx).map_err(to_holding_tx_error)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }
}

#[cfg(test)]
#[path = "income_tests.rs"]
mod tests;
