use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn row(since_pct: Option<i64>) -> PerformancePeriod {
    PerformancePeriod {
        year: 2026,
        month: None,
        end_value: 0,
        previous_value: 0,
        cash_flow: 0,
        asset_flow: 0,
        dividends: 0,
        pnl: 0,
        period_over_period: None,
        year_to_date: None,
        since_inception: Some(PerformanceMetric {
            gain: 0,
            pct: since_pct,
        }),
        annualized_yield: None,
    }
}

fn opening(id: &str, asset: &str, date: &str, total: i64) -> Transaction {
    Transaction::restore(
        id.to_string(),
        "acc-1".to_string(),
        asset.to_string(),
        TransactionType::OpeningBalance,
        day(date),
        from_surface(1_000_000),
        0,
        1_000_000,
        0,
        total,
        None,
        None,
        format!("{date}T00:00:00Z"),
    )
}

// PRF-087 — nothing to explain while every since-inception percentage is present.
#[test]
fn prf_087_no_cause_when_nothing_is_suppressed() {
    let transactions = [opening("o1", "aapl", "2024-01-05", 0)];
    assert_eq!(
        lifetime_unavailable([&row(Some(1)), &row(Some(2))], &transactions),
        None
    );
}

// PRF-087 — the earliest zero-cost opening balance in scope is named.
#[test]
fn prf_087_names_the_earliest_zero_cost_opening_balance() {
    let transactions = [
        opening("o2", "msft", "2024-03-01", 0),
        opening("o0", "cw8", "2023-06-01", 500_000_000),
        opening("o1", "aapl", "2024-01-05", 0),
    ];
    assert_eq!(
        lifetime_unavailable([&row(Some(1)), &row(None)], &transactions),
        Some(LifetimeUnavailable::ZeroCostOpeningBalance {
            account_id: "acc-1".to_string(),
            asset_id: "aapl".to_string(),
            date: "2024-01-05".to_string(),
        })
    );
}

// PRF-087 — without a zero-cost opening balance, the cause is no invested capital.
#[test]
fn prf_087_otherwise_no_invested_capital() {
    let transactions = [opening("o0", "cw8", "2023-06-01", 500_000_000)];
    assert_eq!(
        lifetime_unavailable([&row(None)], &transactions),
        Some(LifetimeUnavailable::NoInvestedCapital)
    );
}
