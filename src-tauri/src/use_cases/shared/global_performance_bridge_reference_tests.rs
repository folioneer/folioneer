use super::*;
use crate::shared::domain::iso_date::to_chrono;
use crate::use_cases::shared::valuation::test_fixtures::{
    a_year_of_transactions, day, euro_rate_on_the_grant_date, priced_assets, transaction_on,
};

// GPF-030 / GPF-040 / SHX-027 — an exchange's date needs a reference rate in the asset-scoped
// read, where its sides are flows; the all-accounts read, where it is none, needs none.
#[test]
fn an_exchange_date_takes_a_rate_in_the_asset_scoped_read_only() {
    let parts = crate::use_cases::shared::valuation::test_fixtures::an_exchange_worth_800();
    let date = day("2024-06-01");
    assert!(reference_rate_dates(&parts, Some("old")).contains(&date));
    assert!(!reference_rate_dates(&parts, None).contains(&date));
}

/// The dollar account of `transactions`, half a euro a dollar on every date.
fn dollar_account(transactions: Vec<Transaction>) -> ConvertedAccount {
    let reference_rate_by_date = transactions
        .iter()
        .map(|transaction| to_chrono(transaction.date))
        .map(|date| (date, 500_000))
        .collect();
    ConvertedAccount {
        cost_basis_method: CostBasisMethod::default(),
        currency: "USD".to_string(),
        reference_currency: "EUR".to_string(),
        transactions,
        priced_assets: priced_assets(),
        rate_map: euro_rate_on_the_grant_date(),
        reference_rate_by_date,
        trade_flows: Vec::new(),
        windowed_trade_flows: Vec::new(),
        dividend_flows: Vec::new(),
    }
}

// GPF-030 — the bridge of a period in the reference currency, each term converted at
// the rate of its date (half a euro a dollar): cash (100 − 20) / 2; in kind the
// opening balance 30 / 2; dividends 6 / 2. Interest and free shares are earned, no
// flow. The first and the last day of the period count, the days around it do not.
#[test]
fn the_account_bridge_converts_each_term_at_the_rate_of_its_date() {
    let bridge = dollar_account(a_year_of_transactions()).bridge_reference(
        None,
        day("2024-01-01"),
        day("2024-12-31"),
    );
    assert_eq!(bridge.cash_flow, 40_000_000);
    assert_eq!(bridge.asset_flow, 15_000_000);
    assert_eq!(bridge.dividends, 3_000_000);
}

// PRF-084 — the bridge of one position: its purchases less its sales are its cash
// flow, (40 − 10) / 2; its opening balance its in-kind flow, 30 / 2; its dividends
// 6 / 2. Free shares and interest are earned, no flow; deposits are not the position's.
#[test]
fn the_position_bridge_takes_trades_as_cash_and_opening_balances_as_in_kind() {
    use TransactionType::*;
    let position = vec![
        transaction_on("stock-usd", Purchase, "2024-01-01", 40_000_000),
        transaction_on("stock-usd", Sell, "2024-02-01", 10_000_000),
        transaction_on("stock-usd", Dividend, "2024-04-01", 6_000_000),
        transaction_on("stock-usd", OpeningBalance, "2024-05-01", 3_000_000),
        transaction_on("stock-usd", FreeShares, "2024-06-01", 2_000_000),
        transaction_on("stock-usd", Interest, "2024-12-31", 1_000_000),
        transaction_on("system-cash-usd", Deposit, "2024-07-01", 900_000_000),
    ];
    let bridge = dollar_account(position).bridge_reference(
        Some("stock-usd"),
        day("2024-01-01"),
        day("2024-12-31"),
    );
    assert_eq!(bridge.cash_flow, 15_000_000);
    assert_eq!(bridge.asset_flow, 15_000_000);
    assert_eq!(bridge.dividends, 3_000_000);
}
