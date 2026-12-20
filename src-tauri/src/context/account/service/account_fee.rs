//! An Account Fee: a charge the bank takes from the account's cash (AFE).

use super::*;

impl AccountService {
    /// AFE-010 / AFE-020 — records an Account Fee: the account's cash debited by `amount` on
    /// `date`, judged by the cash guard as a withdrawal is (CSH-080, CSH-082).
    pub async fn record_account_fee(
        &self,
        account_id: &str,
        date: Date,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        info!(target: BACKEND, account_id = %account_id, "record_account_fee");
        let mut account = load_account_to_write(&*self.account_repo, account_id).await?;
        let fee = Transaction::new_account_fee(
            account.id.clone(),
            account.cash_asset_id(),
            date,
            amount,
            note,
        )?;
        let fee = account.apply_cash_debit(fee)?;
        save_account(&*self.account_repo, &mut account).await?;
        self.emit_transaction_updated();
        Ok(fee)
    }
}
