//! Two operations of one date and one recorded moment, through the account: they replay by
//! their identifiers, as the ledger is read (TRX-036).

use crate::context::account::domain::entered;
use crate::context::account::domain::{
    Account, CostBasisMethod, Transaction, TransactionType, WriteOffReason,
};
use crate::context::account::error::AccountError;
use crate::context::account::CorrectionTerms;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

/// What a transaction entered before its moment was kept holds.
const UNKNOWN: &str = "1970-01-01T00:00:00Z";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

/// 10 units for `total`, on 2024-02-01, entered at an unknown moment.
fn line(id: &str, kind: TransactionType, total: i64) -> Transaction {
    Transaction::restore(
        id.into(),
        "acc-1".into(),
        "asset-xyz".into(),
        kind,
        day("2024-02-01"),
        from_surface(micro(10)),
        micro(total / 10),
        micro(1),
        0,
        micro(total),
        None,
        None,
        UNKNOWN.into(),
    )
}

/// An account under FIFO that stores these lines in this order, with cash to buy with.
fn account(lines: Vec<Transaction>) -> Account {
    let mut account = Account::restore_with_positions(
        "acc-1".into(),
        "Test".into(),
        String::new(),
        "EUR".into(),
        true,
        Vec::new(),
        lines,
    )
    .with_cost_basis_method(CostBasisMethod::Fifo);
    account
        .record_deposit(entered("2020-01-01"), micro(1_000_000), None)
        .unwrap();
    account
}

fn correct_sale(account: &mut Account, units: i64) -> anyhow::Result<Transaction> {
    account
        .correct_transaction(
            "c-sale",
            CorrectionTerms {
                date: entered("2024-02-01"),
                quantity: from_surface(micro(units)),
                unit_price: micro(300),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .cloned()
}

// TRX-036, CBM-022 — the sale takes the lot of the first purchase by identifier, 10 units at
// 100, though the one at 200 is stored before it: 3 000 − 1 000.
#[test]
fn trx_036_two_purchases_of_one_moment_replay_by_identifier() {
    let mut account = account(vec![
        line("b-purchase", TransactionType::Purchase, 2_000),
        line("a-purchase", TransactionType::Purchase, 1_000),
        line("c-sale", TransactionType::Sell, 3_000),
    ]);
    let sale = correct_sale(&mut account, 10).unwrap();
    assert_eq!(sale.realized_pnl, Some(micro(2_000)));
}

// TRX-036 — the moment entered comes before the identifier, an unknown one first.
#[test]
fn trx_036_the_moment_entered_comes_before_the_identifier() {
    let entered = |id: &str, moment: &str| {
        let mut entered = line(id, TransactionType::Purchase, 1_000);
        entered.created_at = moment.into();
        entered
    };
    let mut lines = [
        entered("a", "2024-02-01T10:00:00Z"),
        entered("b", "2024-02-01T09:00:00Z"),
        entered("d", UNKNOWN),
        entered("c", UNKNOWN),
    ];
    lines.sort_by(Transaction::replay_order);
    assert_eq!(lines.map(|line| line.id), ["c", "d", "b", "a"]);
}

// TRX-036, SEL-030 — a sale corrected counts the purchase of its own moment that comes before
// it: 10 units are held, so 5 can be sold and 11 cannot.
#[test]
fn trx_036_a_corrected_sale_counts_a_purchase_of_its_moment() {
    let stored = || {
        account(vec![
            line("a-purchase", TransactionType::Purchase, 1_000),
            line("c-sale", TransactionType::Sell, 3_000),
        ])
    };
    let sale = correct_sale(&mut stored(), 5).unwrap();
    assert_eq!(sale.quantity, from_surface(micro(5)));

    let refused = correct_sale(&mut stored(), 11).unwrap_err();
    assert!(matches!(
        refused.downcast_ref::<AccountError>(),
        Some(AccountError::Oversell {
            available: 1_000_000_000,
            requested: 1_100_000_000
        })
    ));
}

// TRX-036, WOF-030 — a write-off corrected counts it too.
#[test]
fn trx_036_a_corrected_write_off_counts_a_purchase_of_its_moment() {
    let mut account = account(vec![
        line("a-purchase", TransactionType::Purchase, 1_000),
        line("c-write-off", TransactionType::WriteOff, 0),
    ]);
    let written_off = account
        .correct_write_off(
            "c-write-off",
            entered("2024-02-01"),
            from_surface(micro(5)),
            WriteOffReason::Lost,
            None,
        )
        .unwrap();
    assert_eq!(written_off.realized_pnl, Some(-micro(500)));
}
