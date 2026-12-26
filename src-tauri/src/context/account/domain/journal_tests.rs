use super::*;
use crate::context::account::domain::entered;
use crate::shared::domain::iso_date::day;

// FRA-052 — a line whose group holds several lines names that operation from its first
// line; a line alone, or alone in its group, names none.
#[test]
fn fra_052_a_line_names_the_operation_it_shares() {
    let line = |id: &str, kind: TransactionType, date: &str, group: Option<&str>| {
        let mut line = Transaction::new(
            "acc".into(),
            "dlt".into(),
            kind,
            entered(date),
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
        date: day("2026-06-15"),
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
            date: entered("2024-06-01"),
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
        date: entered("2024-06-01"),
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
        date: entered("2024-06-01"),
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
        day(date),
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
    let journal = AccountJournal::from_transactions(cash_and_trades(), &JournalFilter::default());

    assert_eq!(ids(&journal), vec!["t1", "t2", "t3", "t4", "t5", "t6"]);
}

// TXL-060 / INT-023 — each row carries the cash it moved and the balance after it;
// interest on the cash line brings in its quantity, interest on another asset nothing.
#[test]
fn txl_060_rows_carry_their_cash_and_the_running_balance() {
    let journal = AccountJournal::from_transactions(cash_and_trades(), &JournalFilter::default());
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
