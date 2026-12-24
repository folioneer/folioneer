//! Which transaction gives a rate (FXR-038, FXR-043).

use crate::context::account::domain::{Transaction, TransactionType};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn at_rate(kind: TransactionType, exchange_rate: i64) -> Transaction {
    Transaction::new(
        "acc-1".into(),
        "asset-xyz".into(),
        kind,
        day("2024-02-01"),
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
fn fxr_043_only_a_purchase_at_another_rate_than_one_gives_one() {
    let given = |kind, rate| at_rate(kind, rate).purchase_rate();
    assert_eq!(given(TransactionType::Purchase, 900_000), Some(900_000));
    assert_eq!(given(TransactionType::Purchase, 1_000_000), None);
    assert_eq!(given(TransactionType::Sell, 900_000), None);
}
