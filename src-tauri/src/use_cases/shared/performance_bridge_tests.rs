use super::*;
use crate::context::account::EntryDate;
use crate::shared::domain::iso_date::day as iso_day;
use crate::use_cases::shared::valuation::test_fixtures::{
    a_year_of_transactions, day, euro_rate_on_the_grant_date, priced_assets,
};

// PRF-070/071/072 — the terms of a period's bridge, on figures computed by hand:
// cash 100 − 20; in kind the opening balance 3 × 10; dividends 6. The interest and
// the free shares are earned, no flow: their value lands in the P&L. The first and
// the last day of the period count, the days around it do not.
#[test]
fn the_bridge_of_a_period_sums_what_the_owner_brought_and_the_dividends() {
    let bridge = period_bridge(
        &a_year_of_transactions(),
        &priced_assets(),
        &euro_rate_on_the_grant_date(),
        "USD",
        day("2024-01-01"),
        day("2024-12-31"),
    );
    assert_eq!(bridge.cash_flow, 80_000_000);
    assert_eq!(bridge.asset_flow, 30_000_000);
    assert_eq!(bridge.dividends, 6_000_000);
}

// SHX-026 / PRF-070 — a share exchange moves nothing in or out of the account; SHX-027 /
// PRF-084 — it is a flow of its positions at the value of the shares received, its cash
// part the given position's proceeds.
#[test]
fn a_share_exchange_is_no_flow_of_the_account_and_flows_of_its_positions() {
    use crate::use_cases::shared::valuation::position_transactions;
    use crate::use_cases::shared::valuation::test_fixtures::an_exchange_worth_800;
    let parts = an_exchange_worth_800();
    let bridge = |transactions: &[Transaction], scoped: bool| {
        let span = (day("2024-01-01"), day("2024-12-31"));
        if scoped {
            holding_period_bridge(
                transactions,
                &HashMap::new(),
                &RateMap::new(),
                "EUR",
                span.0,
                span.1,
            )
        } else {
            period_bridge(
                transactions,
                &HashMap::new(),
                &RateMap::new(),
                "EUR",
                span.0,
                span.1,
            )
        }
    };
    let account = bridge(&parts, false);
    assert_eq!((account.cash_flow, account.asset_flow), (0, 0));
    let old = bridge(&position_transactions(&parts, "old"), true);
    assert_eq!(
        (old.cash_flow, old.asset_flow),
        (-100_000_000, -800_000_000)
    );
    let new = bridge(&position_transactions(&parts, "new"), true);
    assert_eq!((new.cash_flow, new.asset_flow), (0, 800_000_000));
}

// FRA-022 — a Fraction counts as a sale: no flow of the account, and its cash a flow out
// of its position.
#[test]
fn a_fraction_counts_as_a_sale_in_the_bridges() {
    let fraction = Transaction::new(
        "acc".to_string(),
        "stock".to_string(),
        TransactionType::Fraction,
        EntryDate::on_the_day(iso_day("2024-06-01")),
        500_000,
        60_000_000,
        1_000_000,
        0,
        30_000_000,
        None,
        None,
    )
    .expect("a fraction");
    let span = (day("2024-01-01"), day("2024-12-31"));
    let none = (&HashMap::new(), &RateMap::new());
    let account = period_bridge(
        std::slice::from_ref(&fraction),
        none.0,
        none.1,
        "EUR",
        span.0,
        span.1,
    );
    assert_eq!((account.cash_flow, account.asset_flow), (0, 0));
    let position = holding_period_bridge(&[fraction], none.0, none.1, "EUR", span.0, span.1);
    assert_eq!((position.cash_flow, position.asset_flow), (-30_000_000, 0));
}

// PRF-084 / PRF-076 — a position's free shares and interest are earned, no flow
// of it: the dollar stock's in-kind flow is its opening balance 3 × 10 alone, and
// the euro stock, free shares only, has none.
#[test]
fn a_positions_credits_are_no_flow_of_its_bridge() {
    let position = |asset_id: &str| -> Vec<Transaction> {
        a_year_of_transactions()
            .into_iter()
            .filter(|transaction| transaction.asset_id == asset_id)
            .collect()
    };
    let dollar_stock = holding_period_bridge(
        &position("stock-usd"),
        &priced_assets(),
        &euro_rate_on_the_grant_date(),
        "USD",
        day("2024-01-01"),
        day("2024-12-31"),
    );
    assert_eq!(
        (dollar_stock.cash_flow, dollar_stock.asset_flow),
        (0, 30_000_000)
    );
    let bridge = holding_period_bridge(
        &position("stock-eur"),
        &priced_assets(),
        &euro_rate_on_the_grant_date(),
        "USD",
        day("2024-01-01"),
        day("2024-12-31"),
    );
    assert_eq!((bridge.cash_flow, bridge.asset_flow), (0, 0));
}
