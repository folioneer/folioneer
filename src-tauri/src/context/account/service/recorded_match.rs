//! Which rows of an imported file the account already holds (IMP-036).

use std::collections::HashMap;

use super::{RecordingOp, TradeOp};
use crate::context::account::domain::{Account, EnteredAmount, TransactionType};

/// IMP-036 — what a transaction must hold to be the one a step records: its type, date and
/// asset, with its quantity and total for a trade, its amount otherwise.
pub(super) struct RecordedKey {
    transaction_type: TransactionType,
    date: String,
    asset_id: String,
    quantity: Option<i64>,
    total_amount: i64,
}

/// The key of a step, its total computed as manual entry computes it (TRX-026, SEL-023);
/// `None` for a step that cannot compute one, which manual entry then refuses.
pub(super) fn recorded_key(op: &RecordingOp, cash_asset_id: &str) -> Option<RecordedKey> {
    let trade = |transaction_type: TransactionType, trade: &TradeOp| {
        let entered = EnteredAmount::UnitPrice {
            unit_price: trade.unit_price,
            exchange_rate: trade.exchange_rate,
            fees: trade.fees,
        };
        let (_, total_amount) =
            Account::preview_trade(transaction_type, &trade.date, trade.quantity, entered).ok()?;
        Some(RecordedKey {
            transaction_type,
            date: trade.date.clone(),
            asset_id: trade.asset_id.clone(),
            quantity: Some(trade.quantity),
            total_amount,
        })
    };
    let cash = |transaction_type: TransactionType, date: &str, amount: i64| {
        Some(RecordedKey {
            transaction_type,
            date: date.to_string(),
            asset_id: cash_asset_id.to_string(),
            quantity: None,
            total_amount: amount,
        })
    };
    match op {
        RecordingOp::Buy(op) => trade(TransactionType::Purchase, op),
        RecordingOp::Sell(op) => trade(TransactionType::Sell, op),
        RecordingOp::Deposit { date, amount, .. } => cash(TransactionType::Deposit, date, *amount),
        RecordingOp::Withdrawal { date, amount, .. } => {
            cash(TransactionType::Withdrawal, date, *amount)
        }
        RecordingOp::Dividend {
            asset_id,
            date,
            amount,
            ..
        } => Some(RecordedKey {
            transaction_type: TransactionType::Dividend,
            date: date.clone(),
            asset_id: asset_id.clone(),
            quantity: None,
            total_amount: *amount,
        }),
        _ => None,
    }
}

/// IMP-036 — the transactions the account held when judging began, each matched once.
#[derive(Default)]
pub(super) struct RecordedTransactions {
    /// The quantities held under each type, date, asset and total.
    quantities: HashMap<(TransactionType, String, String, i64), Vec<i64>>,
}

impl RecordedTransactions {
    pub(super) fn of(account: &Account) -> Self {
        let mut recorded = Self::default();
        for transaction in &account.transactions {
            recorded
                .quantities
                .entry((
                    transaction.transaction_type,
                    transaction.date.clone(),
                    transaction.asset_id.clone(),
                    transaction.total_amount,
                ))
                .or_default()
                .push(transaction.quantity);
        }
        recorded
    }

    /// Whether a transaction not matched yet is the one `key` records; found, it is taken.
    pub(super) fn take(&mut self, key: RecordedKey) -> bool {
        let found = key.quantity;
        let Some(quantities) = self.quantities.get_mut(&(
            key.transaction_type,
            key.date,
            key.asset_id,
            key.total_amount,
        )) else {
            return false;
        };
        let at = match found {
            Some(quantity) => quantities.iter().position(|held| *held == quantity),
            // Matched by the key alone: any quantity held will do.
            None => quantities.len().checked_sub(1),
        };
        at.map(|at| quantities.swap_remove(at)).is_some()
    }
}
