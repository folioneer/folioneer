//! A purchase's rate converts what an account holds when no rate is recorded for the pair
//! (FXR-S2 to FXR-S8, FXR-038, FXR-039, FXR-043). FXR-S1 is with the price movement report,
//! in `price_movement_crud.rs`.

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;

use folioneer_lib::context::account::EntryDate;
use std::sync::Arc;

use folioneer_lib::context::account::AccountError;
use folioneer_lib::context::profile::within_profile;
use folioneer_lib::core::today::reading_at;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::performance::account_performance::AccountPerformanceUseCase;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsResponse, AccountDetailsUseCase,
};
use folioneer_lib::use_cases::portfolio::account_summary::{AccountSummary, AccountSummaryUseCase};
use folioneer_lib::use_cases::portfolio::profile_move::ProfileMoveUseCase;
use folioneer_lib::use_cases::shared::performance::PerformancePeriod;
use folioneer_lib::use_cases::transaction::management_fee::ManagementFeeUseCase;
use folioneer_lib::use_cases::transaction::share_exchange::{
    ShareExchangeError, ShareExchangeRequest, ShareExchangeUseCase,
};
use folioneer_lib::use_cases::transaction::transfer::{
    TransferError, TransferFigures, TransferUseCase,
};
use portfolio::Portfolio;

const TODAY: &str = "2026-04-15";
const EURO: i64 = 1_000_000;

/// `units` bought at 100.00 $ each, with what they cost at `rate` (micro-units) paid in the
/// day itself: the account keeps no cash.
async fn bought(p: &Portfolio, account: &str, asset: &str, date: &str, units: i64, rate: i64) {
    let date = EntryDate::on_the_day(date.parse().expect("a date"));
    folioneer_lib::use_cases::transaction::cash::CashUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
    .record_deposit(account, date, units * 100 * rate, None)
    .await
    .expect("deposit");
    p.trade()
        .buy_holding(
            account,
            TradeFigures {
                asset_id: asset.into(),
                date,
                quantity: from_surface(units * 1_000_000),
                unit_price: 100_000_000,
                exchange_rate: Some(rate),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("purchase");
}

async fn rated(p: &Portfolio, date: &str, rate: i64) {
    p.services
        .currency_service
        .record_currency_rate("USD".into(), "EUR".into(), day(date), rate)
        .await
        .expect("rate");
}

async fn summary(p: &Portfolio, account: &str) -> AccountSummary {
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    reading_at(
        TODAY.parse().expect("a date"),
        summaries.get_account_summaries_for_holder(None),
    )
    .await
    .expect("summaries")
    .summaries
    .into_iter()
    .find(|row| row.id == account)
    .expect("the account's row")
}

async fn details(p: &Portfolio, account: &str, on: Option<&str>) -> AccountDetailsResponse {
    let details = AccountDetailsUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let on = on.map(|date| date.parse().expect("a date"));
    reading_at(
        TODAY.parse().expect("a date"),
        details.get_account_details(account, on),
    )
    .await
    .expect("details")
}

/// The account's value in whole and hundredths of its currency, the same in the accounts list
/// and on its page.
async fn worth(p: &Portfolio, account: &str) -> i64 {
    let row = summary(p, account).await;
    let page = details(p, account, None).await;
    assert_eq!(row.total_global_value, page.total_global_value);
    assert_eq!(row.total_unrealized_pnl, page.total_unrealized_pnl);
    row.total_global_value
}

fn year_end(years: &[PerformancePeriod], year: i32) -> i64 {
    years
        .iter()
        .find(|period| period.year == year)
        .expect("the year")
        .end_value
}

// FXR-S2 — FXR-035, FXR-038, FXR-053, FXR-090: the purchase's rate, at its date, until the
// day's is recorded, and again once that one is deleted.
#[tokio::test]
async fn fxr_s2_a_recorded_rate_takes_over_from_the_purchase() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &account, &ardent, "2026-04-01", 10, 900_000).await;
    p.priced(&ardent, TODAY, 120.0).await;
    assert_eq!(worth(&p, &account).await, 1_080 * EURO);
    let line = &details(&p, &account, None).await.holdings;
    let line = line.iter().find(|h| h.asset_id == ardent).expect("line");
    assert_eq!(line.unrealized_pnl, Some(180 * EURO));
    assert_eq!(
        line.fx_rate_date.map(|date| date.to_string()).as_deref(),
        Some("2026-04-01")
    );

    rated(&p, TODAY, 950_000).await;
    assert_eq!(worth(&p, &account).await, 1_140 * EURO);

    p.services
        .currency_service
        .delete_currency_rate("USD".into(), "EUR".into(), day(TODAY))
        .await
        .expect("deleted");
    assert_eq!(worth(&p, &account).await, 1_080 * EURO);
}

// FXR-S3 — FXR-038: the latest purchase, the last entered on its date.
#[tokio::test]
async fn fxr_s3_the_last_rate_entered_converts_every_share() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    for (date, rate) in [
        ("2026-03-03", 820_000),
        ("2026-03-03", 800_000),
        ("2026-01-10", 900_000),
    ] {
        bought(&p, &account, &ardent, date, 10, rate).await;
    }
    p.priced(&ardent, "2026-04-10", 100.0).await;
    assert_eq!(worth(&p, &account).await, 2_400 * EURO);
}

// FXR-S4 — FXR-038: a recorded rate comes first, even older than the purchase.
#[tokio::test]
async fn fxr_s4_an_older_recorded_rate_comes_before_the_purchase() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    rated(&p, "2026-03-01", 920_000).await;
    bought(&p, &account, &ardent, "2026-03-10", 10, 880_000).await;
    p.priced(&ardent, "2026-04-10", 100.0).await;
    assert_eq!(worth(&p, &account).await, 920 * EURO);
}

// FXR-S5 — FXR-039, FXR-042: the past of an account whose recorded rates start later, on its
// page at a past date, in its performance and in the portfolio's.
#[tokio::test]
async fn fxr_s5_the_past_is_valued_at_the_purchase_rate() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &account, &ardent, "2022-03-15", 10, 950_000).await;
    p.priced(&ardent, "2022-12-30", 100.0).await;
    p.priced(&ardent, "2023-12-29", 120.0).await;
    rated(&p, "2026-04-02", 900_000).await;

    let alone = AccountPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let together = GlobalPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let today = TODAY.parse().expect("a date");
    let alone = reading_at(today, alone.get_account_performance(&account, None))
        .await
        .expect("performance");
    let together = reading_at(today, together.get_global_performance(None, None))
        .await
        .expect("performance");
    for years in [&alone.yearly, &together.yearly] {
        assert_eq!(year_end(years, 2022), 950 * EURO);
        assert_eq!(year_end(years, 2023), 1_140 * EURO);
    }
    let past = details(&p, &account, Some("2022-12-31")).await;
    assert_eq!(past.total_global_value, 950 * EURO);
    let before = details(&p, &account, Some("2022-03-14")).await;
    assert_eq!(before.total_global_value, 0);
}

// ACD-056 / FXR-038 — a window starts at the shares' value at the purchase's rate.
#[tokio::test]
async fn acd_056_a_window_starts_at_the_purchase_rate() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &account, &ardent, "2024-03-15", 10, 950_000).await;
    p.priced(&ardent, "2025-12-31", 100.0).await;
    p.priced(&ardent, TODAY, 120.0).await;
    let page = details(&p, &account, None).await;
    let line = page.holdings.iter().find(|h| h.asset_id == ardent);
    let line = line.expect("line");
    assert_eq!(
        line.period_performance.ytd,
        Some(20_000_000),
        "950 to 1 140"
    );
}

// FXR-S6 — FXR-038: the purchase may be in another account of the profile. TRF-026: the shares
// enter the performance of the account they reach at their value at that rate.
#[tokio::test]
async fn fxr_s6_another_accounts_purchase_converts_shares_moved() {
    let p = Portfolio::new().await;
    let broker = p.account("Broker", "EUR").await;
    let savings = p.account("Savings", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &broker, &ardent, "2026-03-10", 10, 900_000).await;
    let units = from_surface(10_000_000);
    TransferUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    )
    .record_transfer(
        &broker,
        &savings,
        ardent.clone(),
        TransferFigures {
            date: EntryDate::on_the_day("2026-03-20".parse().expect("a date")),
            quantity_sent: units,
            quantity_received: units,
            exchange_rate: None,
            note: None,
        },
    )
    .await
    .expect("transfer");
    p.priced(&ardent, "2026-03-20", 110.0).await;
    p.priced(&ardent, TODAY, 120.0).await;
    assert_eq!(worth(&p, &savings).await, 1_080 * EURO);
    let performance = AccountPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let performance = reading_at(
        TODAY.parse().expect("a date"),
        performance.get_account_performance(&savings, None),
    )
    .await
    .expect("performance");
    let change = performance.monthly[0].year_to_date.as_ref();
    let change = change.expect("a change");
    assert_eq!(change.gain, 90 * EURO, "990 on entry, 1 080 now");
}

// FXR-039 / TRF-022 / SHX-011 — a purchase's rate converts neither a transfer's cost nor a
// share exchange: with no recorded rate, both still ask for one.
#[tokio::test]
async fn fxr_039_a_purchase_rate_records_no_transfer_and_no_exchange() {
    let p = Portfolio::new().await;
    let euros = p.account("Broker", "EUR").await;
    let dollars = p.account("Broker US", "USD").await;
    let ardent = p.stock("ARDENT", "USD").await;
    let bolt = p.stock("BOLT", "USD").await;
    bought(&p, &dollars, &ardent, "2026-02-10", 10, 1_000_000).await;
    bought(&p, &euros, &ardent, "2026-03-10", 10, 900_000).await;
    let units = from_surface(1_000_000);
    let date = EntryDate::on_the_day("2026-03-20".parse().expect("a date"));

    let moved = TransferUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    )
    .record_transfer(
        &dollars,
        &euros,
        ardent.clone(),
        TransferFigures {
            date,
            quantity_sent: units,
            quantity_received: units,
            exchange_rate: None,
            note: None,
        },
    )
    .await;
    assert!(
        matches!(
            moved,
            Err(TransferError::Account(
                AccountError::TransferRateMissing { .. }
            ))
        ),
        "{moved:?}"
    );

    let exchanged = ShareExchangeUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    )
    .record_share_exchange(
        &euros,
        ShareExchangeRequest {
            asset_given_id: ardent,
            asset_received_id: bolt,
            date,
            quantity_given: units,
            quantity_received: units,
            cash_paid: Some(EURO),
            cash_rate: Some(900_000),
            value_received: Some(100 * EURO),
            value_rate: None,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        },
    )
    .await;
    assert!(
        matches!(
            exchanged,
            Err(ShareExchangeError::Account(
                AccountError::ShareExchangeRateMissing { .. }
            ))
        ),
        "{exchanged:?}"
    );
}

// FXR-038 — another profile's purchase gives no rate.
#[tokio::test]
async fn fxr_038_another_profiles_purchase_gives_no_rate() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "USD").await;
    let mine = p.account("Mine", "EUR").await;
    p.opened(&mine, &ardent, "2026-01-05", 10, 90).await;
    p.priced(&ardent, TODAY, 120.0).await;
    let other = p
        .services
        .profile_service
        .create("Léa")
        .await
        .expect("profile");
    let hers = p.account("Hers", "EUR").await;
    ProfileMoveUseCase::new(
        Arc::clone(&p.services.profile_service),
        Arc::clone(&p.services.account_service),
    )
    .move_account(&hers, &other.id)
    .await
    .expect("moved");
    within_profile(other.id, async {
        bought(&p, &hers, &ardent, "2026-03-10", 10, 900_000).await;
    })
    .await;
    assert_eq!(worth(&p, &mine).await, 900 * EURO, "its cost");
}

// FXR-S7 — FXR-034, FXR-043: a purchase at a rate of one gives none, and is passed over for an
// earlier one that gives one. Until then the shares are worth their cost.
#[tokio::test]
async fn fxr_s7_a_purchase_without_its_rate_gives_none() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &account, &ardent, "2026-03-10", 10, 1_000_000).await;
    p.priced(&ardent, TODAY, 120.0).await;
    assert_eq!(worth(&p, &account).await, 1_000 * EURO, "its cost");
    let page = details(&p, &account, None).await;
    let line = page.holdings.iter().find(|h| h.asset_id == ardent);
    let line = line.expect("line");
    assert_eq!(line.unrealized_pnl, None);

    bought(&p, &account, &ardent, "2026-02-10", 10, 900_000).await;
    assert_eq!(worth(&p, &account).await, 2_160 * EURO);
}

// FXR-S8 — FXR-039, FEE-073: a management fee is converted at the purchase's rate.
#[tokio::test]
async fn fxr_s8_a_management_fee_is_worth_its_units_at_the_purchase_rate() {
    let p = Portfolio::new().await;
    let account = p.account("Insurance", "EUR").await;
    p.services
        .account_service
        .update(
            account.clone(),
            "Insurance".into(),
            String::new(),
            "EUR".into(),
            true,
        )
        .await
        .expect("fees turned on");
    let fund = p.stock("FUND", "USD").await;
    bought(&p, &account, &fund, "2026-03-01", 10, 900_000).await;
    p.priced(&fund, "2026-03-20", 50.0).await;
    ManagementFeeUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.fee_schedules),
    )
    .record_management_fee_entry(
        &account,
        fund.clone(),
        EntryDate::on_the_day("2026-03-31".parse().expect("a date")),
        None,
        Some(from_surface(9_000_000)),
        None,
    )
    .await
    .expect("fee");
    for on in [None, Some("2026-04-01")] {
        let page = details(&p, &account, on).await;
        let line = page.holdings.iter().find(|h| h.asset_id == fund);
        let line = line.expect("line");
        assert_eq!(line.management_fees, 45 * EURO);
    }
}

// FXR-039 / PRF-086 — an opening balance enters the performance at its market value, converted
// at the purchase's rate.
#[tokio::test]
async fn fxr_039_an_opening_balance_enters_at_the_purchase_rate() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &account, &ardent, "2025-03-01", 10, 900_000).await;
    p.priced(&ardent, "2025-03-01", 100.0).await;
    p.opened(&account, &ardent, "2026-02-01", 10, 50).await;
    let years = AccountPerformanceUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let years = reading_at(
        TODAY.parse().expect("a date"),
        years.get_account_performance(&account, None),
    )
    .await
    .expect("performance")
    .yearly;
    let this_year = years.iter().find(|period| period.year == 2026);
    let change = this_year.expect("2026").period_over_period.as_ref();
    let change = change.expect("a change");
    assert_eq!(change.gain, 0);
}

// FXR-039 / GPF-011 — a purchase's rate never brings an account into the reference currency.
#[tokio::test]
async fn fxr_039_an_account_is_not_converted_at_a_purchase_rate() {
    let p = Portfolio::new().await;
    let euros = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    bought(&p, &euros, &ardent, "2026-03-10", 10, 900_000).await;
    p.priced(&ardent, TODAY, 120.0).await;
    let dollars = p.account("Broker US", "USD").await;
    p.opened(&dollars, &ardent, "2026-01-05", 10, 90).await;
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let read = reading_at(
        TODAY.parse().expect("a date"),
        summaries.get_account_summaries_for_holder(None),
    )
    .await
    .expect("summaries");
    assert_eq!(read.total.total_global_value, 1_080 * EURO);
    assert!(read.total.incomplete);
}
