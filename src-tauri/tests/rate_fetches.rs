//! Fetching the exchange rates (FXR): the refresh at launch and the history a person asks for.
//!
//! Exercises the full stack: the use cases, the services as the application builds them, a real
//! in-memory database; the rate provider is the one stand-in. The portfolio is invented data.

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;

use folioneer_lib::context::currency::{
    CurrencyRateSource, EurSnapshot, RateHistoryProvider, RateProvider,
};
use folioneer_lib::use_cases::market_data::rate_history_backfill::{
    RateHistoryBackfillError, RateHistoryBackfillUseCase,
};
use folioneer_lib::use_cases::market_data::rate_refresh::{RateRefreshError, RateRefreshUseCase};
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use portfolio::{Outside, Portfolio};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The dollar at 1.1646 for a euro, or no answer; what was asked is kept.
#[derive(Default)]
struct Rates {
    unreachable: bool,
    snapshots: Mutex<usize>,
    ranges: Mutex<Vec<(String, String)>>,
}

impl Rates {
    fn answer(&self, date: &str) -> anyhow::Result<EurSnapshot> {
        if self.unreachable {
            anyhow::bail!("unreachable");
        }
        Ok(EurSnapshot {
            date: day(date),
            rates: HashMap::from([("USD".to_string(), 1_164_600)]),
            source: CurrencyRateSource::Frankfurter,
        })
    }

    fn snapshots(&self) -> usize {
        *self.snapshots.lock().expect("snapshots")
    }

    fn ranges(&self) -> Vec<(String, String)> {
        self.ranges.lock().expect("ranges").clone()
    }
}

#[async_trait::async_trait]
impl RateProvider for Rates {
    async fn fetch_eur_snapshot(&self) -> anyhow::Result<EurSnapshot> {
        *self.snapshots.lock().expect("snapshots") += 1;
        self.answer("2026-09-25")
    }
}

#[async_trait::async_trait]
impl RateHistoryProvider for Rates {
    async fn fetch_eur_range(
        &self,
        from: jiff::civil::Date,
        to: jiff::civil::Date,
    ) -> anyhow::Result<Vec<EurSnapshot>> {
        let asked = (from.to_string(), to.to_string());
        self.ranges.lock().expect("ranges").push(asked);
        Ok(vec![self.answer(&from.to_string())?])
    }
}

async fn portfolio(rates: &Arc<Rates>) -> Portfolio {
    Portfolio::reaching(Outside {
        rates: Some(Arc::clone(rates) as _),
        rate_history: Some(Arc::clone(rates) as _),
        ..Outside::default()
    })
    .await
}

async fn refresh(p: &Portfolio) -> Result<(), RateRefreshError> {
    RateRefreshUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    )
    .refresh()
    .await
}

async fn backfill(p: &Portfolio) -> Result<u32, RateHistoryBackfillError> {
    RateHistoryBackfillUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    )
    .backfill()
    .await
}

/// The pairs followed, each with the day of its latest rate.
async fn pairs(p: &Portfolio) -> Vec<(String, Option<String>)> {
    let pairs = p.services.currency_service.list_currency_pairs().await;
    pairs
        .expect("pairs")
        .into_iter()
        .map(|pair| {
            let name = format!("{}/{}", pair.from_currency, pair.to_currency);
            (name, pair.latest_rate_date.map(|date| date.to_string()))
        })
        .collect()
}

fn dollar_rate_of(day: Option<&str>) -> Vec<(String, Option<String>)> {
    vec![("USD/EUR".to_string(), day.map(str::to_string))]
}

// FXR-071/075 — the launch refresh follows the pair of a foreign holding and records its
// current rate, with no price fetch involved.
#[tokio::test]
async fn fxr_075_the_launch_refresh_follows_holding_pairs_and_records_their_current_rate() {
    let rates = Arc::new(Rates::default());
    let p = portfolio(&rates).await;
    let account = p.account("Broker", "EUR").await;
    let dollar_stock = p.stock("AAPL", "USD").await;
    p.opened(&account, &dollar_stock, "2024-01-02", 1, 100)
        .await;

    refresh(&p).await.expect("refresh");

    assert_eq!(pairs(&p).await, dollar_rate_of(Some("2026-09-25")));
    assert_eq!(rates.snapshots(), 1);
}

// FXR-015 — a dollar account with no foreign holding still has its pair to the reference
// currency followed and its rate recorded, so the total is not left partial.
#[tokio::test]
async fn fxr_015_an_account_in_another_currency_reaches_the_reference_currency() {
    let p = portfolio(&Arc::default()).await;
    p.account("Brokerage", "USD").await;

    refresh(&p).await.expect("refresh");

    assert_eq!(pairs(&p).await, dollar_rate_of(Some("2026-09-25")));
}

// FXR-075 — a provider that does not answer is silent: the refresh succeeds, the pair is
// followed, no rate is written.
#[tokio::test]
async fn fxr_075_the_launch_refresh_is_silent_when_no_provider_answers() {
    let p = portfolio(&Arc::new(Rates {
        unreachable: true,
        ..Rates::default()
    }))
    .await;
    p.account("Brokerage", "USD").await;

    assert_eq!(refresh(&p).await, Ok(()));
    assert_eq!(pairs(&p).await, dollar_rate_of(None));
}

// The accounts cannot be read: both say so, before any request.
#[tokio::test]
async fn accounts_that_cannot_be_read_stop_the_fetch() {
    let rates = Arc::new(Rates::default());
    let p = portfolio(&rates).await;
    p.damaged("accounts").await;

    assert_eq!(refresh(&p).await, Err(RateRefreshError::DatabaseError));
    let history = backfill(&p).await;
    assert!(
        matches!(history, Err(RateHistoryBackfillError::DatabaseError)),
        "{history:?}"
    );
    assert_eq!(rates.snapshots(), 0);
    assert_eq!(rates.ranges(), []);
}

// FXR-111 — with no transaction anywhere there is no first day to ask from: nothing is asked,
// nothing written.
#[tokio::test]
async fn fxr_111_without_any_transaction_nothing_is_asked() {
    let rates = Arc::new(Rates::default());
    let p = portfolio(&rates).await;
    p.account("Brokerage", "USD").await;

    let written = backfill(&p).await.expect("backfill");
    assert_eq!(written, 0);
    assert_eq!(rates.ranges(), []);
}

// FXR-111 — the history starts seven days before the earliest transaction of all
// accounts, so one dated on a day without a rate has one, and runs through today. FXR-112 — the pair of a foreign holding is followed first, so an asset bought since
// the last launch is covered at once.
#[tokio::test]
async fn fxr_111_the_history_starts_a_week_before_the_earliest_transaction_of_all_accounts() {
    let rates = Arc::new(Rates::default());
    let p = portfolio(&rates).await;
    let (first, second) = (
        p.account("First", "EUR").await,
        p.account("Second", "EUR").await,
    );
    let dollar_stock = p.stock("AAPL", "USD").await;
    p.opened(&first, &dollar_stock, "2026-06-15", 1, 100).await;
    p.opened(&second, &dollar_stock, "2026-03-05", 1, 100).await;
    let euro_stock = p.stock("ACM", "EUR").await;
    p.opened(&second, &euro_stock, "2026-08-10", 1, 100).await;
    assert_eq!(pairs(&p).await, []);

    let today = || jiff::ZonedDateTime::now().date().to_string();
    let before = today();
    let written = backfill(&p).await.expect("backfill");
    assert_eq!(written, 1);

    let ranges = rates.ranges();
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].0, "2026-02-26");
    // The day may change while the test runs.
    assert!([before, today()].contains(&ranges[0].1), "{ranges:?}");
    assert_eq!(pairs(&p).await, dollar_rate_of(Some("2026-02-26")));
}

/// A provider with no rate on 1 January 2024: the last before it is of 29 December 2023.
struct Holiday;

#[async_trait::async_trait]
impl RateHistoryProvider for Holiday {
    async fn fetch_eur_range(
        &self,
        from: jiff::civil::Date,
        _to: jiff::civil::Date,
    ) -> anyhow::Result<Vec<EurSnapshot>> {
        let published = ["2023-12-28", "2023-12-29", "2024-01-02", "2024-01-03"];
        let days = published.into_iter().filter(|one| day(one) >= from);
        days.map(|day| Rates::default().answer(day)).collect()
    }
}

#[tokio::test]
async fn fxr_s10_a_first_operation_on_a_holiday() {
    let p = Portfolio::reaching(Outside {
        rate_history: Some(Arc::new(Holiday)),
        ..Outside::default()
    })
    .await;
    let account = p.account("Broker", "USD").await;
    let stock = p.stock("ARD", "USD").await;
    p.opened(&account, &stock, "2024-01-01", 10, 100).await;
    p.priced(&stock, "2024-01-03", 110.0).await;

    backfill(&p).await.expect("backfill");

    let rates = p
        .services
        .currency_service
        .list_currency_rates("USD".into(), "EUR".into());
    let first = rates.await.expect("rates").pop().expect("a first rate");
    assert_eq!(first.date, day("2023-12-28"));
    let summaries = AccountSummaryUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::clone(&p.services.currency_service),
    );
    let total = summaries.get_account_summaries().await.expect("read").total;
    assert!(total.total_unrealized_pnl.is_some());
    assert!(!total.incomplete);
}
