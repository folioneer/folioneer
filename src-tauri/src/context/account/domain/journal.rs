//! The account journal (TXL-060): every transaction of an account in date order, each
//! with the cash it took out or brought in and the account's cash balance after it.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};

use super::{Account, AgentRecording, Transaction, TransactionType, TransactionView};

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
    pub date: String,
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
    pub fn from_transactions(mut transactions: Vec<Transaction>, filter: &JournalFilter) -> Self {
        transactions.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| a.created_at.cmp(&b.created_at))
                .then_with(|| a.id.cmp(&b.id))
        });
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
                    date: line.date.clone(),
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
mod tests {
    use super::*;

    // FRA-052 — a line whose group holds several lines names that operation from its first
    // line; a line alone, or alone in its group, names none.
    #[test]
    fn fra_052_a_line_names_the_operation_it_shares() {
        let line = |id: &str, kind: TransactionType, date: &str, group: Option<&str>| {
            let mut line = Transaction::new(
                "acc".into(),
                "dlt".into(),
                kind,
                date.into(),
                40_000_000,
                45_500_000,
                1_000_000,
                0,
                18_200_000,
                None,
                None,
            )
            .expect("a line")
            .with_operation_group_id(group.map(str::to_string));
            line.id = id.into();
            line
        };
        let lines = vec![
            line(
                "fraction",
                TransactionType::Fraction,
                "2026-06-19",
                Some("g"),
            ),
            line("bought", TransactionType::Purchase, "2026-06-15", Some("g")),
            line("alone", TransactionType::Sell, "2026-06-20", Some("h")),
            line("none", TransactionType::Sell, "2026-06-21", None),
        ];
        let journal = AccountJournal::from_transactions(lines.clone(), &JournalFilter::default());
        let operation = |id: &str| {
            journal
                .rows
                .iter()
                .find(|row| row.transaction.id == id)
                .expect("a row")
                .operation
                .clone()
        };
        let shared = JournalOperation {
            lines: 2,
            transaction_type: TransactionType::Purchase,
            asset_id: "dlt".into(),
            date: "2026-06-15".into(),
            spin_off: false,
        };
        assert_eq!(operation("fraction"), Some(shared.clone()));
        assert_eq!(operation("bought"), Some(shared.clone()));
        assert_eq!(operation("alone"), None);
        assert_eq!(operation("none"), None);

        // Whatever the filter and the order shown: counted over the account, first line oldest.
        let only_fractions = AccountJournal::from_transactions(
            lines,
            &JournalFilter {
                transaction_type: Some(TransactionType::Fraction),
                newest_first: true,
                ..JournalFilter::default()
            },
        );
        assert_eq!(only_fractions.rows.len(), 1);
        assert_eq!(only_fractions.rows[0].operation, Some(shared));
    }

    // FRA-052 / SHX-052A — a spin-off recorded with its Fraction: every line of the group names
    // an operation that is a spin-off; an exchange's group names one that is not.
    #[test]
    fn fra_052_a_spin_offs_operation_says_so() {
        let operation_of = |spin_off: bool| {
            let entry = crate::context::account::ShareExchangeEntry {
                asset_given_id: "old".into(),
                asset_received_id: "new".into(),
                given_currency: "EUR".into(),
                received_currency: "EUR".into(),
                date: "2024-06-01".into(),
                quantity_given: if spin_off { 0 } else { 1_000_000_000 },
                quantity_received: 400_000_000,
                cash_paid: None,
                value_received: None,
                value_rate: 1_000_000,
                note: None,
                spin_off,
                spin_off_percentage: None,
                fraction: None,
            };
            let lines: Vec<Transaction> = Transaction::share_exchange_parts("s", "acc", entry)
                .expect("parts")
                .into_iter()
                .map(|part| part.with_operation_group_id(Some("g".into())))
                .collect();
            let journal = AccountJournal::from_transactions(lines, &JournalFilter::default());
            journal
                .rows
                .iter()
                .map(|row| row.operation.as_ref().map(|operation| operation.spin_off))
                .collect::<Vec<_>>()
        };
        assert_eq!(operation_of(true), vec![Some(true), Some(true)]);
        assert_eq!(operation_of(false), vec![Some(false), Some(false)]);
    }

    // SHX-052A / #524 — both parts of a spin-off say so in the journal; an exchange's do not.
    #[test]
    fn shx_052a_a_spin_offs_parts_say_so() {
        let entry = |spin_off: bool| crate::context::account::ShareExchangeEntry {
            asset_given_id: "old".into(),
            asset_received_id: "new".into(),
            given_currency: "EUR".into(),
            received_currency: "EUR".into(),
            date: "2024-06-01".into(),
            quantity_given: if spin_off { 0 } else { 1_000_000_000 },
            quantity_received: 400_000_000,
            cash_paid: None,
            value_received: None,
            value_rate: 1_000_000,
            note: None,
            spin_off,
            spin_off_percentage: spin_off.then_some(25_000_000),
            fraction: None,
        };
        let spun = Transaction::share_exchange_parts("s", "acc", entry(true)).expect("parts");
        let journal = AccountJournal::from_transactions(spun, &JournalFilter::default());
        assert_eq!(journal.rows.len(), 2);
        assert!(journal.rows.iter().all(|row| row.share_exchange_spin_off));
        let exchanged = Transaction::share_exchange_parts("x", "acc", entry(false)).expect("parts");
        let journal = AccountJournal::from_transactions(exchanged, &JournalFilter::default());
        assert_eq!(journal.rows.len(), 2);
        assert!(journal.rows.iter().all(|row| !row.share_exchange_spin_off));
    }

    // SHX-050 — each part of a share exchange names the asset on its other side, and carries
    // its link and the value of the shares received.
    #[test]
    fn shx_050_a_part_names_the_asset_on_its_other_side() {
        let entry = crate::context::account::ShareExchangeEntry {
            asset_given_id: "old".into(),
            asset_received_id: "new".into(),
            given_currency: "EUR".into(),
            received_currency: "EUR".into(),
            date: "2024-06-01".into(),
            quantity_given: 1_000_000_000,
            quantity_received: 400_000_000,
            cash_paid: Some((100_000_000, 1_000_000)),
            value_received: Some(200_000_000),
            value_rate: 1_000_000,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        };
        let parts = Transaction::share_exchange_parts("x", "acc", entry).expect("parts");
        let journal = AccountJournal::from_transactions(parts.clone(), &JournalFilter::default());
        let other = |kind: TransactionType| {
            journal
                .rows
                .iter()
                .find(|row| row.transaction.transaction_type == kind)
                .and_then(|row| row.share_exchange_asset_id.clone())
        };
        assert_eq!(
            other(TransactionType::ShareExchangeGiven).as_deref(),
            Some("new")
        );
        assert_eq!(
            other(TransactionType::ShareExchangeCash).as_deref(),
            Some("new")
        );
        assert_eq!(
            other(TransactionType::ShareExchangeReceived).as_deref(),
            Some("old")
        );
        let received = journal
            .rows
            .iter()
            .find(|row| row.transaction.transaction_type == TransactionType::ShareExchangeReceived)
            .expect("a received side");
        assert_eq!(received.transaction.share_exchange_id.as_deref(), Some("x"));
        assert_eq!(received.transaction.value_received, Some(200_000_000));

        // A filter on the asset given up still names the asset received.
        let filtered = AccountJournal::from_transactions(
            parts,
            &JournalFilter {
                asset_id: Some("old".into()),
                ..JournalFilter::default()
            },
        );
        assert_eq!(filtered.rows.len(), 2, "the given side and the cash part");
        assert!(filtered
            .rows
            .iter()
            .all(|row| row.share_exchange_asset_id.as_deref() == Some("new")));
    }

    const M: i64 = 1_000_000;

    fn tx(
        id: &str,
        asset_id: &str,
        kind: TransactionType,
        date: &str,
        created_at: &str,
        quantity: i64,
        total_amount: i64,
    ) -> Transaction {
        Transaction::restore(
            id.to_string(),
            "account-1".to_string(),
            asset_id.to_string(),
            kind,
            date.to_string(),
            crate::shared::domain::quantity::stored_for(asset_id, quantity),
            0,
            M,
            0,
            total_amount,
            None,
            None,
            created_at.to_string(),
        )
    }

    fn cash_and_trades() -> Vec<Transaction> {
        vec![
            // Entered out of order: the journal orders by date, then entry.
            tx(
                "t4",
                "aapl",
                TransactionType::Dividend,
                "2026-01-05",
                "c4",
                M,
                5 * M,
            ),
            tx(
                "t1",
                "system-cash-eur",
                TransactionType::Deposit,
                "2026-01-01",
                "c1",
                100 * M,
                100 * M,
            ),
            tx(
                "t3",
                "aapl",
                TransactionType::Purchase,
                "2026-01-02",
                "c3",
                2 * M,
                30 * M,
            ),
            tx(
                "t2",
                "msft",
                TransactionType::OpeningBalance,
                "2026-01-02",
                "c2",
                M,
                50 * M,
            ),
            tx(
                "t5",
                "system-cash-eur",
                TransactionType::Interest,
                "2026-01-06",
                "c5",
                2 * M,
                0,
            ),
            tx(
                "t6",
                "aapl",
                TransactionType::Interest,
                "2026-01-07",
                "c6",
                3 * M,
                0,
            ),
        ]
    }

    fn ids(journal: &AccountJournal) -> Vec<&str> {
        journal
            .rows
            .iter()
            .map(|row| row.transaction.id.as_str())
            .collect()
    }

    // TXL-060 — rows run oldest first: by date, then in the order entered.
    #[test]
    fn txl_060_rows_run_by_date_then_entry() {
        let journal =
            AccountJournal::from_transactions(cash_and_trades(), &JournalFilter::default());

        assert_eq!(ids(&journal), vec!["t1", "t2", "t3", "t4", "t5", "t6"]);
    }

    // TXL-060 / INT-023 — each row carries the cash it moved and the balance after it;
    // interest on the cash line brings in its quantity, interest on another asset nothing.
    #[test]
    fn txl_060_rows_carry_their_cash_and_the_running_balance() {
        let journal =
            AccountJournal::from_transactions(cash_and_trades(), &JournalFilter::default());
        let cells: Vec<(Option<i64>, Option<i64>, i64)> = journal
            .rows
            .iter()
            .map(|row| (row.cash_out, row.cash_in, row.cash_balance))
            .collect();

        assert_eq!(
            cells,
            vec![
                (None, Some(100 * M), 100 * M),
                (None, None, 100 * M),
                (Some(30 * M), None, 70 * M),
                (None, Some(5 * M), 75 * M),
                (None, Some(2 * M), 77 * M),
                (None, None, 77 * M),
            ]
        );
    }

    // TXL-060 / CSH-082B — the balance keeps the order entered: within a day whose credit
    // was entered after its debit a row reads below zero, the day's last row never.
    #[test]
    fn txl_060_the_balance_keeps_the_order_entered_within_a_day() {
        let day = vec![
            tx(
                "t1",
                "system-cash-eur",
                TransactionType::Withdrawal,
                "2026-01-01",
                "c1",
                30 * M,
                30 * M,
            ),
            tx(
                "t2",
                "system-cash-eur",
                TransactionType::Deposit,
                "2026-01-01",
                "c2",
                30 * M,
                30 * M,
            ),
        ];

        let journal = AccountJournal::from_transactions(day, &JournalFilter::default());

        let balances: Vec<i64> = journal.rows.iter().map(|row| row.cash_balance).collect();
        assert_eq!(balances, vec![-30 * M, 0]);
    }

    // TXL-060 — the filter picks rows; the balance still runs over every transaction.
    #[test]
    fn txl_060_the_filter_keeps_rows_but_not_the_balance() {
        let journal = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                asset_id: Some("aapl".to_string()),
                transaction_type: None,
                amount_min: Some(5 * M),
                amount_max: Some(30 * M),
                newest_first: false,
            },
        );

        assert_eq!(ids(&journal), vec!["t3", "t4"]);
        assert_eq!(journal.rows[1].cash_balance, 75 * M);

        let by_type = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                transaction_type: Some(TransactionType::Interest),
                ..JournalFilter::default()
            },
        );
        assert_eq!(ids(&by_type), vec!["t5", "t6"]);
    }

    // TXL-060 — the filter choices come from the whole account, in order of first appearance.
    #[test]
    fn txl_060_lists_the_assets_and_types_present() {
        let journal = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                asset_id: Some("nothing".to_string()),
                ..JournalFilter::default()
            },
        );

        assert!(journal.rows.is_empty());
        assert!(journal.has_transactions);
        assert_eq!(journal.asset_ids, vec!["system-cash-eur", "msft", "aapl"]);
        assert_eq!(
            journal.transaction_types,
            vec![
                TransactionType::Deposit,
                TransactionType::OpeningBalance,
                TransactionType::Purchase,
                TransactionType::Dividend,
                TransactionType::Interest,
            ]
        );

        let empty = AccountJournal::from_transactions(Vec::new(), &JournalFilter::default());
        assert!(!empty.has_transactions);
        assert!(empty.asset_ids.is_empty());
    }

    // TXL-060 — newest first reverses the rows; each keeps its balance.
    #[test]
    fn txl_060_newest_first_reverses_the_rows() {
        let journal = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                newest_first: true,
                ..JournalFilter::default()
            },
        );

        assert_eq!(ids(&journal), vec!["t6", "t5", "t4", "t3", "t2", "t1"]);
        assert_eq!(journal.rows[0].cash_balance, 77 * M);
    }

    // TXL-060 — the amount bounds compare the recorded total: interest records none, and a
    // lowest total above the highest keeps no row.
    #[test]
    fn txl_060_amount_bounds_compare_the_recorded_total() {
        let from_one = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                amount_min: Some(1),
                ..JournalFilter::default()
            },
        );
        assert_eq!(ids(&from_one), vec!["t1", "t2", "t3", "t4"]);

        let crossed = AccountJournal::from_transactions(
            cash_and_trades(),
            &JournalFilter {
                amount_min: Some(10 * M),
                amount_max: Some(5 * M),
                ..JournalFilter::default()
            },
        );
        assert!(crossed.rows.is_empty());
    }
}
