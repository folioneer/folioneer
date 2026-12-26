use super::*;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

fn row(year: i32, since_pct: Option<i64>) -> PerformancePeriod {
    PerformancePeriod {
        year,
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
        since_inception_explained: false,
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

/// The cause named for the yearly `rows` of `transactions`, read on 26 December 2026.
fn cause(
    rows: &mut [PerformancePeriod],
    transactions: &[Transaction],
) -> Option<LifetimeUnavailable> {
    let earliest = transactions.iter().map(|t| t.date).min().expect("one");
    explain_lifetime(
        [rows, &mut []],
        transactions,
        to_chrono(earliest),
        to_chrono(day("2026-12-26")),
    )
}

// PRF-087 — nothing to explain while every since-inception percentage is present.
#[test]
fn prf_087_no_cause_when_nothing_is_suppressed() {
    let transactions = [opening("o1", "aapl", "2024-01-05", 0)];
    let mut rows = [row(2025, Some(1)), row(2024, Some(2))];
    assert_eq!(cause(&mut rows, &transactions), None);
    assert!(rows.iter().all(|row| !row.since_inception_explained));
}

// PRF-087, PRF-088 — the earliest zero-cost opening balance in scope is named, for the rows
// whose percentage is absent.
#[test]
fn prf_087_names_the_earliest_zero_cost_opening_balance() {
    let transactions = [
        opening("o2", "msft", "2024-03-01", 0),
        opening("o0", "cw8", "2023-06-01", 500_000_000),
        opening("o1", "aapl", "2024-01-05", 0),
    ];
    let mut rows = [row(2024, None), row(2023, Some(1))];
    assert_eq!(
        cause(&mut rows, &transactions),
        Some(LifetimeUnavailable::ZeroCostOpeningBalance {
            account_id: "acc-1".to_string(),
            asset_id: "aapl".to_string(),
            date: "2024-01-05".to_string(),
        })
    );
    assert_eq!(rows.map(|row| row.since_inception_explained), [true, false]);
}

// PRF-087 — without a zero-cost opening balance, the cause is no invested capital.
#[test]
fn prf_087_otherwise_no_invested_capital() {
    let transactions = [opening("o0", "cw8", "2023-06-01", 500_000_000)];
    assert_eq!(
        cause(&mut [row(2023, None)], &transactions),
        Some(LifetimeUnavailable::NoInvestedCapital)
    );
}

// PRF-089 — a row that ends on the first transaction's day has no cause, even when a later row
// has one.
#[test]
fn prf_089_the_first_day_has_no_cause_of_its_own() {
    let transactions = [opening("o0", "cw8", "2024-12-31", 500_000_000)];
    assert_eq!(
        cause(&mut [row(2025, Some(1)), row(2024, None)], &transactions),
        None
    );

    let mut rows = [row(2025, None), row(2024, None)];
    assert_eq!(
        cause(&mut rows, &transactions),
        Some(LifetimeUnavailable::NoInvestedCapital)
    );
    assert_eq!(rows.map(|row| row.since_inception_explained), [true, false]);
}

// PRF-089 — an opening balance at a total cost of 0, recorded that first day, is its cause; one
// recorded later is not.
#[test]
fn prf_089_a_zero_cost_opening_balance_explains_the_first_day() {
    let transactions = [opening("o0", "cw8", "2024-12-31", 0)];
    let mut rows = [row(2024, None)];
    assert!(cause(&mut rows, &transactions).is_some());
    assert!(rows[0].since_inception_explained);

    let transactions = [
        opening("o0", "cw8", "2024-12-31", 500_000_000),
        opening("o1", "aapl", "2025-02-03", 0),
    ];
    assert_eq!(
        cause(&mut [row(2025, Some(1)), row(2024, None)], &transactions),
        None
    );
}
