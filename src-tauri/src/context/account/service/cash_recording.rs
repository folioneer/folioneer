//! A deposit into an account's cash and a withdrawal from it (CSH-022, CSH-032).

use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{RecordingOp, Transaction};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// Records a Deposit (CSH-022) — cash inflow into the account.
    ///
    /// Application-layer composition: loads the Account, builds the Transaction
    /// via `Transaction::new_deposit` (TRX-020 enforced by the factory), applies
    /// it via `Account::apply_deposit` (CSH-080 enforced by the aggregate),
    /// then saves atomically. Returns a typed `AccountError` — no
    /// `anyhow` at this boundary; the caller (orchestrator / api) propagates
    /// the typed enum directly.
    pub async fn record_deposit(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, amount = amount, "record_deposit");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Deposit { date, amount, note }.apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }

    /// Records a Withdrawal (CSH-032) — cash outflow from the account.
    ///
    /// Application-layer composition mirroring `record_deposit`. Raises
    /// `InsufficientCash` (CSH-080) when the cash does not cover it on its date or leaves a
    /// later day short (CSH-031, CSH-082) — the replay inside `Account::apply_cash_debit`
    /// judges it.
    pub async fn record_withdrawal(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, amount = amount, "record_withdrawal");
        let mut account = self.loaded_to_write(account_id).await?;
        let tx = RecordingOp::Withdrawal { date, amount, note }.apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(tx)
    }
}

#[cfg(test)]
#[path = "cash_recording_tests.rs"]
mod tests;
