use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

const ARDENT: &str = "ardent";

/// A stored transaction on Ardent, of `units` and an amount of `total`.
fn stored(kind: TransactionType, date: &str, units: i64, total: i64) -> Transaction {
    Transaction::restore(
        format!("{kind:?}-{date}"),
        "account".to_string(),
        ARDENT.to_string(),
        kind,
        day(date),
        from_surface(units * 1_000_000),
        0,
        1_000_000,
        0,
        total * 1_000_000,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

/// The dividends counted after 10 units bought for 1 000.00, a dividend of 50.00, then `next`
/// of 4 units.
fn counted_after(next: TransactionType) -> i64 {
    let ledger = [
        stored(TransactionType::Purchase, "2026-01-05", 10, 1_000),
        stored(TransactionType::Dividend, "2026-02-02", 0, 50),
        stored(next, "2026-03-02", 4, 0),
    ];
    let method = CostBasisMethod::WeightedAverage;
    Account::dividends_counted(&ledger, ARDENT, None, method)
}

// DIV-074 — four tenths of the cost leave, so do four tenths of the dividends.
#[test]
fn div_074_what_takes_cost_away_takes_the_same_share_of_the_dividends() {
    for kind in [
        TransactionType::Sell,
        TransactionType::Fraction,
        TransactionType::WriteOff,
        TransactionType::TransferOut,
        TransactionType::ShareExchangeGiven,
    ] {
        assert_eq!(counted_after(kind), 30_000_000, "{kind:?}");
    }
}

// DIV-077 — units that come in, or go as a fee, leave every dividend counted.
#[test]
fn div_077_what_leaves_the_cost_keeps_every_dividend() {
    for kind in [
        TransactionType::FreeShares,
        TransactionType::Interest,
        TransactionType::ManagementFee,
        TransactionType::TransferIn,
        TransactionType::ShareExchangeReceived,
    ] {
        assert_eq!(counted_after(kind), 50_000_000, "{kind:?}");
    }
}

#[test]
fn div_071_a_later_dividend_is_not_counted_on_a_past_day() {
    let ledger = [
        stored(TransactionType::Purchase, "2026-01-05", 10, 1_000),
        stored(TransactionType::Dividend, "2026-02-02", 0, 50),
    ];
    let method = CostBasisMethod::WeightedAverage;
    let on = |date| Account::dividends_counted(&ledger, ARDENT, Some(day(date)), method);
    assert_eq!((on("2026-02-01"), on("2026-02-02")), (0, 50_000_000));
}
