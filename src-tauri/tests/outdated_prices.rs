//! MKT-206 / MKT-209 — the holdings whose price is outdated, read with the account summaries:
//! which, where, worth what, and since when.

#[path = "common/portfolio.rs"]
mod portfolio;

use std::sync::Arc;

use folioneer_lib::context::asset::{AssetClass, AssetKind, CreateAssetDTO, SYSTEM_CATEGORY_ID};
use folioneer_lib::core::today::reading_at;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::portfolio::account_summary::{
    AccountSummaries, AccountSummaryUseCase,
};
use portfolio::Portfolio;

/// The day the summaries are read on, a Tuesday.
const TODAY: &str = "2026-12-01";
/// Three weeks before it.
const OLD: &str = "2026-11-10";
const OLDER: &str = "2026-10-22";

/// A crypto asset, priced on a market, so that its price can be outdated (MKT-205); its id.
async fn crypto(p: &Portfolio, name: &str, currency: &str) -> String {
    p.services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: Some(AssetKind::Crypto),
            name: name.into(),
            reference: name.to_uppercase().replace(char::is_whitespace, ""),
            isin: None,
            class: AssetClass::DigitalAsset,
            currency: currency.into(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.into(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id
}

async fn read(p: &Portfolio, holder: Option<&str>) -> AccountSummaries {
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    reading_at(
        TODAY.parse().expect("a date"),
        summaries.get_account_summaries_for_holder(holder.map(str::to_string)),
    )
    .await
    .expect("summaries")
}

/// Each line of the list: its account, its asset, its value in whole units, its price's date.
fn lines(read: &AccountSummaries) -> Vec<(&str, &str, Option<i64>, String)> {
    read.outdated_prices
        .iter()
        .map(|price| {
            (
                price.account_name.as_str(),
                price.asset_name.as_str(),
                price.value.map(|value| value / 1_000_000),
                price.price_date.to_string(),
            )
        })
        .collect()
}

// MKT-209 / ACC-007 — at one date, the accounts' names come in the order of the window's list.
#[tokio::test]
async fn mkt_209_the_accounts_come_in_the_windows_order() {
    let p = Portfolio::new().await;
    let coin = crypto(&p, "Coin", "EUR").await;
    p.priced(&coin, OLD, 10.0).await;
    for name in ["Zurich", "Œuvres", "Paris", "Épargne"] {
        let account = p.account(name, "EUR").await;
        p.opened(&account, &coin, "2026-01-05", 1, 10).await;
    }
    let read = read(&p, None).await;
    let names: Vec<&str> = lines(&read).iter().map(|line| line.0).collect();
    assert_eq!(names, ["Épargne", "Œuvres", "Paris", "Zurich"]);
}

// MKT-209 — the oldest price first, then the account's name, then the asset's, case ignored; a
// recent price, a holding with no price and one sold are not listed, and the list has as many
// lines as the total counts.
#[tokio::test]
async fn mkt_209_the_outdated_prices_are_listed_oldest_first() {
    let p = Portfolio::new().await;
    let (bank, savings) = (
        p.account("bank", "EUR").await,
        p.account("Savings", "EUR").await,
    );
    for (name, account, priced_on) in [
        ("Zeta", &savings, Some(OLDER)),
        ("Beta", &savings, Some(OLD)),
        ("beta two", &bank, Some(OLD)),
        ("Alpha", &bank, Some(OLD)),
        ("Fresh", &bank, Some(TODAY)),
        ("Unpriced", &bank, None),
    ] {
        let asset = crypto(&p, name, "EUR").await;
        p.opened(account, &asset, "2020-01-02", 10, 5).await;
        if let Some(day) = priced_on {
            p.priced(&asset, day, 7.0).await;
        }
    }
    let sold = crypto(&p, "Sold", "EUR").await;
    p.services
        .asset_service
        .seed_cash_asset("EUR")
        .await
        .expect("cash asset");
    p.opened(&bank, &sold, "2020-01-02", 10, 5).await;
    p.sold(&bank, &sold, "2020-02-03", 10, 6).await;
    p.priced(&sold, OLD, 7.0).await;

    let read = read(&p, None).await;
    assert_eq!(
        lines(&read),
        [
            ("Savings", "Zeta", Some(70), OLDER.to_string()),
            ("bank", "Alpha", Some(70), OLD.to_string()),
            ("bank", "beta two", Some(70), OLD.to_string()),
            ("Savings", "Beta", Some(70), OLD.to_string()),
        ]
    );
    assert_eq!(read.total.outdated_price_count, 4);
    assert_eq!(read.outdated_prices[0].account_id, savings);
}

// MKT-S8 — one price, two accounts: a line for each, and a new price takes both away.
#[tokio::test]
async fn mkt_s8_a_new_price_takes_both_accounts_lines_away() {
    let p = Portfolio::new().await;
    let fund = crypto(&p, "Fund", "EUR").await;
    for (name, units) in [("Broker", 10), ("Life insurance", 20)] {
        let account = p.account(name, "EUR").await;
        p.opened(&account, &fund, "2020-01-02", units, 5).await;
    }
    p.priced(&fund, OLD, 7.0).await;
    let before = read(&p, None).await;
    assert_eq!(
        lines(&before),
        [
            ("Broker", "Fund", Some(70), OLD.to_string()),
            ("Life insurance", "Fund", Some(140), OLD.to_string()),
        ]
    );
    assert_eq!(before.total.outdated_price_count, 2);

    p.priced(&fund, TODAY, 8.0).await;
    let after = read(&p, None).await;
    assert!(after.outdated_prices.is_empty());
    assert_eq!(after.total.outdated_price_count, 0);
}

// MKT-S9 / ACC-051A — one person's accounts on screen: the list stays everyone's.
#[tokio::test]
async fn mkt_s9_the_list_stays_everyones_when_one_holder_is_shown() {
    let p = Portfolio::new().await;
    for (holder, assets) in [("Paul", vec!["One"]), ("Mia", vec!["Two", "Three"])] {
        let account = p.account(holder, "EUR").await;
        p.services
            .account_service
            .set_holder(&account, Some(holder.to_string()))
            .await
            .expect("holder");
        for name in assets {
            let asset = crypto(&p, name, "EUR").await;
            p.opened(&account, &asset, "2020-01-02", 1, 5).await;
            p.priced(&asset, OLD, 7.0).await;
        }
    }
    let read = read(&p, Some("Paul")).await;
    assert_eq!(read.summaries.len(), 1, "Paul's account alone");
    assert_eq!(read.outdated_prices.len(), 3);
    assert_eq!(read.total.outdated_price_count, 3);
}

// MKT-S10 / FXR-034 — an old price in a currency with no rate: listed, with no value; with a
// rate, its value is in the account's currency.
#[tokio::test]
async fn mkt_s10_a_price_no_rate_converts_is_listed_without_a_value() {
    let p = Portfolio::new().await;
    let broker = p.account("Broker", "EUR").await;
    let fund = crypto(&p, "Fund", "CHF").await;
    p.opened(&broker, &fund, "2020-01-02", 10, 5).await;
    p.priced(&fund, OLD, 7.0).await;
    let without = read(&p, None).await;
    assert_eq!(lines(&without), [("Broker", "Fund", None, OLD.to_string())]);
    assert_eq!(without.outdated_prices[0].currency, "EUR");

    p.services
        .currency_service
        .record_currency_rate("CHF".into(), "EUR".into(), "2026-11-30".into(), 2_000_000)
        .await
        .expect("rate");
    let with = read(&p, None).await;
    assert_eq!(
        lines(&with),
        [("Broker", "Fund", Some(140), OLD.to_string())]
    );
    assert_eq!(with.summaries[0].total_global_value, 140_000_000);
}

// MKT-206 — the account's page judges its prices, and a read with a date judges nothing: today
// given as a date, as a past one.
#[tokio::test]
async fn mkt_206_a_read_with_a_date_judges_no_price() {
    let p = Portfolio::new().await;
    let broker = p.account("Broker", "EUR").await;
    let fund = crypto(&p, "Fund", "EUR").await;
    p.opened(&broker, &fund, "2020-01-02", 10, 5).await;
    p.priced(&fund, OLD, 7.0).await;
    let details = AccountDetailsUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    for (as_of, count) in [(None, 1), (Some(TODAY), 0), (Some("2026-11-20"), 0)] {
        let page = reading_at(
            TODAY.parse().expect("a date"),
            details.get_account_details(
                &broker,
                as_of.map(|date| date.parse().expect("a date written YYYY-MM-DD")),
            ),
        )
        .await
        .expect("details");
        let judged: Vec<&str> = page
            .holdings
            .iter()
            .filter(|holding| holding.price_outdated)
            .map(|holding| holding.asset_name.as_str())
            .collect();
        assert_eq!(page.outdated_price_count, count, "{as_of:?}");
        assert_eq!(judged.len() as i64, count, "{as_of:?}");
        assert!(
            page.holdings
                .iter()
                .any(|holding| holding.asset_name == "Fund"),
            "{as_of:?}: the holding is read"
        );
    }
}
