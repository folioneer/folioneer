//! What recording takes, and how it applies to an account: one operation, entered in the window,
//! by name or from a file, or previewed (AGT-072).

use crate::context::account::domain::EntryDate;

use crate::context::account::domain::{
    Account, PaymentTerms, TradeOp, Transaction, WriteOffReason,
};
use crate::context::account::error::{to_holding_tx_error, AccountError};

/// A recording an agent previews (AGT-072): what the account's recording takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingOp {
    /// A purchase.
    Buy(TradeOp),
    /// A sale.
    Sell(TradeOp),
    /// A deposit of `amount` into the account's cash (CSH-022).
    Deposit {
        /// The date.
        date: EntryDate,
        /// The amount (micro-units).
        amount: i64,
        /// The note.
        note: Option<String>,
    },
    /// A withdrawal of `amount` from the account's cash (CSH-032).
    Withdrawal {
        /// The date.
        date: EntryDate,
        /// The amount (micro-units).
        amount: i64,
        /// The note.
        note: Option<String>,
    },
    /// An Account Fee of `amount`, debited from the account's cash (AFE-020).
    AccountFee {
        /// The date.
        date: EntryDate,
        /// The amount (micro-units).
        amount: i64,
        /// The note.
        note: Option<String>,
    },
    /// A dividend paid by `asset_id` (DIV-023).
    Dividend {
        /// The paying asset.
        asset_id: String,
        /// Its date, its amount and currency, its rate and its note.
        terms: PaymentTerms,
    },
    /// A return of capital of `asset_id` (ROC-020).
    ReturnOfCapital {
        /// The asset that paid it back.
        asset_id: String,
        /// Its date, its total received and currency, its rate and its note.
        terms: PaymentTerms,
    },
    /// Free shares of `asset_id` received (FSD-022).
    FreeShares {
        /// The distributing asset.
        asset_id: String,
        /// The date.
        date: EntryDate,
        /// The quantity received (micro-units).
        quantity: i64,
        /// The note.
        note: Option<String>,
    },
    /// A split of `factor` (micro-scaled).
    Split {
        /// The asset split.
        asset_id: String,
        /// The date.
        date: EntryDate,
        /// The factor (micro-units).
        factor: i64,
        /// The note.
        note: Option<String>,
    },
    /// A write-off of `quantity` of `asset_id` (WOF-020).
    WriteOff {
        /// The asset written off.
        asset_id: String,
        /// The date.
        date: EntryDate,
        /// The quantity written off (micro-units).
        quantity: i64,
        /// Why it left.
        reason: WriteOffReason,
        /// The note.
        note: Option<String>,
    },
}

impl RecordingOp {
    /// The date the recording is made on.
    pub fn date(&self) -> EntryDate {
        match self {
            Self::Buy(trade) | Self::Sell(trade) => trade.date,
            Self::Deposit { date, .. }
            | Self::Withdrawal { date, .. }
            | Self::AccountFee { date, .. }
            | Self::FreeShares { date, .. }
            | Self::Split { date, .. }
            | Self::WriteOff { date, .. } => *date,
            Self::Dividend { terms, .. } | Self::ReturnOfCapital { terms, .. } => terms.date,
        }
    }

    /// A recording applied to `account` in memory — what recording saves and
    /// a preview drops (AGT-072).
    pub(crate) fn apply_to(self, account: &mut Account) -> Result<Transaction, AccountError> {
        match self {
            Self::Buy(trade) => account
                .buy_holding(trade)
                .map_err(to_holding_tx_error)
                .cloned(),
            Self::Sell(trade) => account
                .sell_holding(trade)
                .map_err(to_holding_tx_error)
                .cloned(),
            Self::Deposit { date, amount, note } => {
                let tx = Transaction::new_deposit(
                    account.id.clone(),
                    account.cash_asset_id(),
                    date,
                    amount,
                    note,
                )?;
                Ok(account.apply_deposit(tx)?)
            }
            Self::Withdrawal { date, amount, note } => {
                let tx = Transaction::new_withdrawal(
                    account.id.clone(),
                    account.cash_asset_id(),
                    date,
                    amount,
                    note,
                )?;
                Ok(account.apply_cash_debit(tx)?)
            }
            Self::AccountFee { date, amount, note } => {
                let tx = Transaction::new_account_fee(
                    account.id.clone(),
                    account.cash_asset_id(),
                    date,
                    amount,
                    note,
                )?;
                Ok(account.apply_cash_debit(tx)?)
            }
            Self::Dividend { asset_id, terms } => {
                let tx = Transaction::dividend(account.id.clone(), asset_id, terms)?;
                Ok(account.apply_dividend(tx)?)
            }
            Self::ReturnOfCapital { asset_id, terms } => account
                .record_return_of_capital(asset_id, terms)
                .map_err(to_holding_tx_error),
            Self::FreeShares {
                asset_id,
                date,
                quantity,
                note,
            } => {
                let tx =
                    Transaction::free_shares(account.id.clone(), asset_id, date, quantity, note)?;
                account.apply_free_shares(tx).map_err(to_holding_tx_error)
            }
            Self::Split {
                asset_id,
                date,
                factor,
                note,
            } => {
                let tx = Transaction::split(account.id.clone(), asset_id, date, factor, note)?;
                account.apply_split(tx).map_err(to_holding_tx_error)
            }
            Self::WriteOff {
                asset_id,
                date,
                quantity,
                reason,
                note,
            } => {
                let tx = Transaction::write_off(
                    account.id.clone(),
                    asset_id,
                    date,
                    quantity,
                    reason,
                    note,
                )?;
                account.apply_write_off(tx).map_err(to_holding_tx_error)
            }
        }
    }
}
