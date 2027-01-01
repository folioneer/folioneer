//! What is said of a holding with no price, counted at its cost: each period of the performance
//! of an account, of the whole portfolio and of one asset (PRF-028, PRF-S13, PRF-S14), and the
//! value its line shows (MKT-143).

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::core::today::reading_at;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::performance::account_performance::{
    AccountPerformanceResponse, AccountPerformanceUseCase, PerformancePeriod,
};
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use portfolio::Portfolio;
use std::sync::Arc;

const THOUSAND: i64 = 1_000_000_000;
/// The day everything is read on.
const TODAY: &str = "2026-06-30";

async fn portfolio() -> Portfolio {
    let p = Portfolio::new().await;
    for currency in ["EUR", "USD"] {
        let cash = p.services.asset_service.seed_cash_asset(currency).await;
        cash.expect("the cash line");
    }
    p
}

/// The id of an account that paid in 1 000.00 of its currency for each of `funds`, and bought
/// 10 units of each with it, in March 2025.
async fn account_holding(p: &Portfolio, name: &str, currency: &str, funds: &[&str]) -> String {
    let account = p.account(name, currency).await;
    let date = EntryDate::on_the_day(day("2025-03-03"));
    for fund in funds {
        p.services
            .account_service
            .record_deposit(&account, date, THOUSAND, None)
            .await
            .expect("a deposit");
        p.trade()
            .buy_holding(
                &account,
                TradeFigures {
                    asset_id: fund.to_string(),
                    date,
                    quantity: from_surface(10_000_000),
                    unit_price: THOUSAND / 10,
                    exchange_rate: Some(1_000_000),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("a purchase");
    }
    account
}

async fn of_account(p: &Portfolio, id: &str, asset: Option<&str>) -> AccountPerformanceResponse {
    let read = AccountPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    reading_at(day(TODAY), read.get_account_performance(id, asset))
        .await
        .expect("the account's performance")
}

async fn of_portfolio(p: &Portfolio) -> AccountPerformanceResponse {
    let read = GlobalPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    reading_at(day(TODAY), read.get_global_performance(None, None))
        .await
        .expect("the portfolio's performance")
}

/// The value each line of the account's page shows, by asset.
async fn values_shown(p: &Portfolio, account: &str) -> Vec<(String, Option<i64>)> {
    let page = AccountDetailsUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let read = reading_at(day(TODAY), page.get_account_details(account, None)).await;
    let lines = read.expect("the account's page").holdings;
    lines
        .into_iter()
        .map(|line| (line.asset_name, line.current_value))
        .collect()
}

/// Each row's year, value, gain and assets counted at their cost.
fn told(rows: &[PerformancePeriod]) -> Vec<(i32, i64, i64, Vec<&str>)> {
    rows.iter()
        .map(|row| {
            let names = row.at_cost.iter().map(String::as_str).collect();
            (row.year, row.end_value, row.pnl, names)
        })
        .collect()
}

#[tokio::test]
async fn prf_s13_a_fund_nobody_priced_is_said_at_its_cost_each_year() {
    let p = portfolio().await;
    let beta = p.stock("Beta Fund", "EUR").await;
    let account = account_holding(&p, "Nadia", "EUR", &[&beta]).await;
    let expected = vec![
        (2026, THOUSAND, 0, vec!["Beta Fund"]),
        (2025, THOUSAND, 0, vec!["Beta Fund"]),
    ];
    let of_account = of_account(&p, &account, None).await;
    assert_eq!(told(&of_account.yearly), expected);
    assert!(of_account
        .monthly
        .iter()
        .all(|row| row.at_cost == ["Beta Fund"]));
    let of_portfolio = of_portfolio(&p).await;
    assert_eq!(told(&of_portfolio.yearly), expected);
    assert!(of_portfolio
        .monthly
        .iter()
        .all(|row| row.at_cost == ["Beta Fund"]));
}

#[tokio::test]
async fn prf_s14_a_first_price_the_year_after_leaves_the_year_before_at_its_cost() {
    let p = portfolio().await;
    let beta = p.stock("Beta Fund", "EUR").await;
    let account = account_holding(&p, "Tristan", "EUR", &[&beta]).await;
    p.priced(&beta, "2026-06-30", 108.5).await;
    assert_eq!(
        told(&of_account(&p, &account, None).await.yearly),
        [
            (2026, 1_085_000_000, 85_000_000, vec![]),
            (2025, THOUSAND, 0, vec!["Beta Fund"]),
        ]
    );
}

#[tokio::test]
async fn prf_028_the_assets_at_their_cost_are_named_once_each_in_the_order_of_names() {
    let p = portfolio().await;
    let mut funds = Vec::new();
    for name in ["Zephyr", "éclair", "Beta Fund"] {
        funds.push(p.stock(name, "EUR").await);
    }
    let [zephyr, eclair, beta] = [&funds[0], &funds[1], &funds[2]].map(String::as_str);
    let account = account_holding(&p, "First", "EUR", &[zephyr, eclair, beta]).await;
    account_holding(&p, "Second", "EUR", &[beta]).await;

    let named = |rows: AccountPerformanceResponse| rows.yearly[0].at_cost.clone();
    assert_eq!(
        named(of_account(&p, &account, None).await),
        ["Beta Fund", "éclair", "Zephyr"]
    );
    assert_eq!(
        named(of_portfolio(&p).await),
        ["Beta Fund", "éclair", "Zephyr"]
    );
    assert_eq!(
        named(of_account(&p, &account, Some(eclair)).await),
        ["éclair"]
    );
}

#[tokio::test]
async fn prf_028_neither_an_account_that_counts_for_nothing_nor_a_missing_rate_names_an_asset() {
    let p = portfolio().await;
    let beta = p.stock("Beta Fund", "USD").await;
    let dollars = account_holding(&p, "Dollars", "USD", &[&beta]).await;
    let acme = p.stock("Acme", "USD").await;
    let euros = account_holding(&p, "Euros", "EUR", &[&acme]).await;
    p.priced(&acme, "2025-03-03", 100.0).await;

    assert_eq!(
        of_account(&p, &dollars, None).await.yearly[0].at_cost,
        ["Beta Fund"]
    );
    assert_eq!(
        told(&of_account(&p, &euros, None).await.yearly)[0],
        (2026, THOUSAND, 0, vec![])
    );
    assert_eq!(
        told(&of_portfolio(&p).await.yearly)[0],
        (2026, THOUSAND, 0, vec![])
    );
}

#[tokio::test]
async fn mkt_143_a_line_with_no_price_shows_its_cost_in_the_account_s_currency_alone() {
    let p = portfolio().await;
    let beta = p.stock("Beta Fund", "EUR").await;
    let globex = p.stock("Globex", "USD").await;
    let account = account_holding(&p, "Broker", "EUR", &[&beta, &globex]).await;
    let shown = values_shown(&p, &account).await;
    let of = |name: &str| {
        shown
            .iter()
            .find(|(asset, _)| asset == name)
            .map(|line| line.1)
    };
    assert_eq!(of("Beta Fund"), Some(Some(THOUSAND)));
    assert_eq!(of("Globex"), Some(None));
    assert_eq!(
        shown.iter().filter(|line| line.1.is_none()).count(),
        2,
        "{shown:?}"
    );
}
