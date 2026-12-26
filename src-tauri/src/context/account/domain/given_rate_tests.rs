//! Which transaction gives a rate (FXR-038, FXR-043).

use crate::context::account::domain::entered;
use crate::context::account::domain::{CorrectedRate, Transaction, TransactionType};
use crate::shared::domain::quantity::from_surface;

fn at_rate(kind: TransactionType, exchange_rate: i64) -> Transaction {
    Transaction::new(
        "acc-1".into(),
        "asset-xyz".into(),
        kind,
        entered("2024-02-01"),
        from_surface(10_000_000),
        100_000_000,
        exchange_rate,
        0,
        900_000_000,
        None,
        None,
    )
    .expect("transaction")
}

#[test]
fn fxr_043_a_purchase_and_an_opening_balance_at_another_rate_than_one_give_one() {
    let given = |kind, rate| at_rate(kind, rate).given_rate();
    assert_eq!(given(TransactionType::Purchase, 900_000), Some(900_000));
    assert_eq!(given(TransactionType::Purchase, 1_000_000), None);
    assert_eq!(
        given(TransactionType::OpeningBalance, 900_000),
        Some(900_000)
    );
    assert_eq!(given(TransactionType::OpeningBalance, 1_000_000), None);
    assert_eq!(given(TransactionType::Sell, 900_000), None);
}

// TRX-014 / TRX-051 / DIV-040 — what a correction asks for, and what is checked of it.
#[test]
fn trx_051_a_correction_keeps_the_rate_recorded_if_there_is_one() {
    use CorrectedRate::{Checked, CheckedAfterFigures, Kept};
    let asked = |kind, rate, given| at_rate(kind, rate).corrected_rate(given);
    let opening = |rate, given| asked(TransactionType::OpeningBalance, rate, given);
    assert_eq!(opening(900_000, None), CheckedAfterFigures(Some(900_000)));
    assert_eq!(opening(1_000_000, None), CheckedAfterFigures(None));
    assert_eq!(opening(1_000_000, Some(2)), CheckedAfterFigures(Some(2)));
    for kind in [TransactionType::Purchase, TransactionType::Sell] {
        assert_eq!(asked(kind, 900_000, None), Kept(900_000));
        assert_eq!(asked(kind, 900_000, Some(900_000)), Kept(900_000));
        assert_eq!(asked(kind, 900_000, Some(2)), Checked(Some(2)));
    }
    let dividend = |given| asked(TransactionType::Dividend, 1_000_000, given);
    assert_eq!(dividend(None), Checked(Some(1_000_000)));
    assert_eq!(dividend(Some(2)), Checked(Some(2)));
    let fraction = asked(TransactionType::Fraction, 1_000_000, Some(2));
    assert_eq!(fraction, Kept(2));
}
