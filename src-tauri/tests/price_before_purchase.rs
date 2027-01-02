//! An asset priced before any account holds it (MKT-070, MKT-075A).

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use portfolio::Portfolio;
use std::sync::Arc;

#[tokio::test]
async fn mkt_s18_a_price_before_the_first_purchase() {
    let p = Portfolio::new().await;
    p.services
        .asset_service
        .seed_cash_asset("EUR")
        .await
        .expect("the cash line");
    let account = p.account("Broker", "EUR").await;
    let fund = p.stock("FUND", "EUR").await;
    p.priced(&fund, "2026-06-10", 104.20).await;
    p.bought(&account, &fund, "2026-06-09", 10, 100).await;

    let page = AccountDetailsUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let read = page.get_account_details(&account, Some(day("2026-06-10")));
    let lines = read.await.expect("the account's page").holdings;
    let line = lines.iter().find(|line| line.asset_id == fund);
    let value = line.expect("the fund is held").current_value;
    assert_eq!(value, Some(1_042_000_000));
}
