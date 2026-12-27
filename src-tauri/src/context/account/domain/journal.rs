//! The account journal (TXL-060): every transaction of an account in date order, each
//! with the cash it took out or brought in and the account's cash balance after it.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};

use super::{
    Account, AgentRecording, ReturnOfCapitalFigures, Transaction, TransactionType, TransactionView,
};

/// The cash a transaction moves on the account's cash line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashEffect {
    /// Cash brought in, in account-currency micro-units.
    In(i64),
    /// Cash taken out, in account-currency micro-units.
    Out(i64),
    /// No cash moved.
    None,
}

impl CashEffect {
    /// The effect on the balance: positive when cash comes in.
    pub fn signed(self) -> i64 {
        match self {
            CashEffect::In(amount) => amount,
            CashEffect::Out(amount) => -amount,
            CashEffect::None => 0,
        }
    }
}

/// Which rows of the account journal are listed, and in which order (TXL-060). A field
/// left empty keeps every row; the amount bounds are inclusive and compare the recorded
/// total, so a lowest total above the highest keeps no row.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct JournalFilter {
    /// Only the transactions of this asset.
    pub asset_id: Option<String>,
    /// Only the transactions of this type.
    pub transaction_type: Option<TransactionType>,
    /// Only the transactions whose total is at least this (micro-units).
    pub amount_min: Option<i64>,
    /// Only the transactions whose total is at most this (micro-units).
    pub amount_max: Option<i64>,
    /// Newest first instead of oldest first.
    pub newest_first: bool,
}

/// One transaction of the account journal with its cash columns.
#[derive(Debug, Clone, Serialize, Type)]
pub struct JournalRow {
    /// The transaction.
    pub transaction: TransactionView,
    /// Cash it took out (micro-units), or none.
    pub cash_out: Option<i64>,
    /// Cash it brought in (micro-units), or none.
    pub cash_in: Option<i64>,
    /// The account's cash balance after it, over every transaction of the account
    /// whatever the filter (micro-units).
    pub cash_balance: i64,
    /// The agent session that recorded it; none for a transaction the owner typed (AGT-045).
    pub recorded_by: Option<AgentRecording>,
    /// TRF-062 — for a part of a transfer, the transfer's other account; none otherwise,
    /// and none for a part left alone (TRF-041).
    pub transfer_account_id: Option<String>,
    /// SHX-050 — for a part of a share exchange, the asset on its other side: the asset
    /// received on the given side and the cash part, the asset given up on the received side;
    /// none otherwise.
    pub share_exchange_asset_id: Option<String>,
    /// SHX-052A — true on both parts of a spin-off; false otherwise.
    pub share_exchange_spin_off: bool,
    /// FRA-052 — for a line whose operation group holds several lines of the account, that
    /// operation; none otherwise.
    pub operation: Option<JournalOperation>,
    /// ROC-050 — for a return of capital, what the replay computes at its place; none
    /// otherwise.
    pub return_of_capital: Option<ReturnOfCapitalFigures>,
}

/// FRA-052 — the operation a journal line shares with other lines of its account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct JournalOperation {
    /// How many lines of the account carry its group.
    pub lines: u32,
    /// Its first line's type: the operation itself (FRA-024B).
    pub transaction_type: TransactionType,
    /// Its first line's asset.
    pub asset_id: String,
    /// Its first line's date.
    #[specta(type = String)]
    pub date: Date,
    /// SHX-052A — its first line is a part of a spin-off.
    pub spin_off: bool,
}

/// The account journal of one account, filtered (TXL-060).
#[derive(Debug, Clone, Serialize, Type)]
pub struct AccountJournal {
    /// The rows the filter keeps, oldest first — by date, then in the order entered — or
    /// newest first when the filter asks.
    pub rows: Vec<JournalRow>,
    /// The assets the account has transactions for, in order of first appearance.
    pub asset_ids: Vec<String>,
    /// The transaction types the account has, in order of first appearance.
    pub transaction_types: Vec<TransactionType>,
    /// The account has at least one transaction, whatever the filter.
    pub has_transactions: bool,
}

impl AccountJournal {
    /// TXL-060 — builds the journal of an account from all its transactions: the cash
    /// balance runs over every transaction in date order, then the filter picks the rows.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub fn from_transactions(mut transactions: Vec<Transaction>, filter: &JournalFilter) -> Self {
        transactions.sort_by(Transaction::replay_order);
        let mut asset_ids: Vec<String> = Vec::new();
        let mut transaction_types: Vec<TransactionType> = Vec::new();
        let has_transactions = !transactions.is_empty();
        // SHX-050 — each exchange's two assets, read from its parts in this account.
        let mut exchange_assets: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
        // SHX-052A — the exchanges that are spin-offs, read from their given sides.
        let mut spin_offs: HashSet<String> = HashSet::new();
        for part in &transactions {
            let Some(id) = &part.share_exchange_id else {
                continue;
            };
            if part.is_spin_off_given() {
                spin_offs.insert(id.clone());
            }
            let assets = exchange_assets.entry(id.clone()).or_default();
            match part.transaction_type {
                TransactionType::ShareExchangeGiven => assets.0 = Some(part.asset_id.clone()),
                TransactionType::ShareExchangeReceived => assets.1 = Some(part.asset_id.clone()),
                _ => {}
            }
        }
        // SHX-052A — a part of a spin-off, for its row and for the operation it begins.
        let spin_off_part = |line: &Transaction| {
            line.share_exchange_id
                .as_ref()
                .is_some_and(|id| spin_offs.contains(id))
        };
        // FRA-052 — each group's lines and its first line, in the replay order.
        let mut groups: HashMap<String, JournalOperation> = HashMap::new();
        for line in &transactions {
            let Some(id) = &line.operation_group_id else {
                continue;
            };
            groups
                .entry(id.clone())
                .and_modify(|operation| operation.lines += 1)
                .or_insert_with(|| JournalOperation {
                    lines: 1,
                    transaction_type: line.transaction_type,
                    asset_id: line.asset_id.clone(),
                    date: line.date,
                    spin_off: spin_off_part(line),
                });
        }
        let mut balance: i128 = 0;
        let mut rows = Vec::with_capacity(transactions.len());
        for transaction in transactions {
            if !asset_ids.contains(&transaction.asset_id) {
                asset_ids.push(transaction.asset_id.clone());
            }
            if !transaction_types.contains(&transaction.transaction_type) {
                transaction_types.push(transaction.transaction_type);
            }
            let effect = Account::cash_effect(&transaction);
            balance += effect.signed() as i128;
            if !filter.keeps(&transaction) {
                continue;
            }
            let (cash_out, cash_in) = match effect {
                CashEffect::In(amount) => (None, Some(amount)),
                CashEffect::Out(amount) => (Some(amount), None),
                CashEffect::None => (None, None),
            };
            let operation = transaction
                .operation_group_id
                .as_ref()
                .and_then(|id| groups.get(id))
                .filter(|operation| operation.lines > 1)
                .cloned();
            rows.push(JournalRow {
                operation,
                transaction: TransactionView::from(&transaction),
                cash_out,
                cash_in,
                cash_balance: i64::try_from(balance).unwrap_or(if balance < 0 {
                    i64::MIN
                } else {
                    i64::MAX
                }),
                recorded_by: None,
                return_of_capital: None,
                transfer_account_id: None,
                share_exchange_spin_off: spin_off_part(&transaction),
                share_exchange_asset_id: transaction
                    .share_exchange_id
                    .as_ref()
                    .and_then(|id| exchange_assets.get(id))
                    .and_then(|(given, received)| {
                        if transaction.transaction_type == TransactionType::ShareExchangeReceived {
                            given.clone()
                        } else {
                            received.clone()
                        }
                    }),
            });
        }
        if filter.newest_first {
            rows.reverse();
        }
        Self {
            rows,
            asset_ids,
            transaction_types,
            has_transactions,
        }
    }
}

impl JournalFilter {
    fn keeps(&self, transaction: &Transaction) -> bool {
        self.asset_id
            .as_ref()
            .is_none_or(|asset_id| &transaction.asset_id == asset_id)
            && self
                .transaction_type
                .is_none_or(|kind| transaction.transaction_type == kind)
            && self
                .amount_min
                .is_none_or(|min| transaction.total_amount >= min)
            && self
                .amount_max
                .is_none_or(|max| transaction.total_amount <= max)
    }
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
