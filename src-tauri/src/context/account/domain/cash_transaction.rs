//! The transactions of an account's cash line: a deposit, a withdrawal, an account fee
//! and the sides of a cash transfer.

use super::transaction::{Transaction, TransactionType};
use crate::context::account::domain::EntryDate;
use crate::context::account::error::AccountError;
use std::result::Result as StdResult;

impl Transaction {
    /// Factory: builds a Deposit transaction with cash-specific defaults
    /// (`unit_price = 1.0` micros, `exchange_rate = 1.0` micros, `fees = 0`,
    /// `total_amount = amount`).
    ///
    /// CSH-021 — `amount <= 0` is rejected here as `AmountNotPositive` so the
    /// FE sees the cash-specific error code. The check fires BEFORE the
    /// generic `Transaction::new` validator (which would otherwise raise the
    /// less-specific `QuantityNotPositive`).
    pub fn new_deposit(
        account_id: String,
        cash_asset_id: String,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        Self::new(
            account_id,
            cash_asset_id,
            TransactionType::Deposit,
            date,
            amount,
            1_000_000,
            1_000_000,
            0,
            amount,
            note,
            None,
        )
    }

    /// Factory: builds a Withdrawal transaction with cash-specific defaults.
    /// Same shape as `new_deposit` but with `TransactionType::Withdrawal`.
    ///
    /// CSH-031 — `amount <= 0` is rejected here as `AmountNotPositive`
    /// (mirrors `new_deposit`). CSH-080 (insufficient cash) is enforced by
    /// `Account::apply_cash_debit`, not here — this factory only validates
    /// the transaction itself.
    pub fn new_withdrawal(
        account_id: String,
        cash_asset_id: String,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        Self::new(
            account_id,
            cash_asset_id,
            TransactionType::Withdrawal,
            date,
            amount,
            1_000_000,
            1_000_000,
            0,
            amount,
            note,
            None,
        )
    }

    /// Factory: builds an Account Fee, refused as a withdrawal is (AFE-010).
    pub fn new_account_fee(
        account_id: String,
        cash_asset_id: String,
        date: EntryDate,
        amount: i64,
        note: Option<String>,
    ) -> StdResult<Self, AccountError> {
        let mut fee = Self::new_withdrawal(account_id, cash_asset_id, date, amount, note)?;
        fee.transaction_type = TransactionType::AccountFee;
        Ok(fee)
    }

    /// Factory: one side of the cash transfer `transfer_id` (TRF-070): `amount` of the
    /// account's Cash Asset on its date, at a unit price of one (EXP-031), its cost the
    /// amount. `exchange_rate` is the rate a transfer in was converted at, one on a transfer
    /// out. TRF-071 — the amount is strictly positive and within the Cash Asset's largest
    /// quantity (TRX-024C); the date and the rate are checked as `new_transfer_side` does.
    #[allow(
        clippy::too_many_arguments,
        reason = "a side's own figures, each a plain value, as `new_transfer_side` takes them"
    )]
    pub fn new_cash_transfer_side(
        account_id: String,
        cash_asset_id: String,
        transaction_type: TransactionType,
        date: EntryDate,
        amount: i64,
        exchange_rate: i64,
        note: Option<String>,
        transfer_id: String,
    ) -> StdResult<Self, AccountError> {
        if amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        let mut side = Self::new_transfer_side(
            account_id,
            cash_asset_id,
            transaction_type,
            date,
            amount,
            amount,
            exchange_rate,
            note,
            transfer_id,
        )?;
        side.unit_price = 1_000_000;
        Ok(side)
    }

    /// TRF-070 — whether this is a side of a cash transfer: a transfer in or out of a Cash
    /// Asset.
    pub fn is_cash_transfer_side(&self) -> bool {
        matches!(
            self.transaction_type,
            TransactionType::TransferIn | TransactionType::TransferOut
        ) && crate::core::cash::is_cash_asset(&self.asset_id)
    }
}
