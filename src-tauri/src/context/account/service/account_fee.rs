//! An Account Fee: a charge the bank takes from the account's cash (AFE).

use super::{save_account, AccountService};
use crate::context::account::domain::EntryDate;
use crate::context::account::domain::{RecordingOp, Transaction};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use tracing::info;

impl AccountService {
    /// AFE-010 / AFE-020 — records an Account Fee: the account's cash debited by `amount` on
    /// `date`, judged by the cash guard as a withdrawal is (CSH-080, CSH-082).
    pub async fn record_account_fee(
        &self,
        account_id: &str,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_account_fee");
        let mut account = self.loaded_to_write(account_id).await?;
        let fee = RecordingOp::AccountFee { date, amount, note }.apply_to(&mut account)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(fee)
    }
}
