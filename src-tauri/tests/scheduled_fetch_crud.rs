/// Integration tests for the scheduled-fetch use case (SPF spec).
///
/// Exercises the full stack through the public `folioneer_lib` API:
/// `ScheduledFetchOrchestrator` → real in-memory SQLite (via
/// `SqliteScheduledFetchRepository`). The OS scheduler is the inert
/// `NoopScheduler` — the same adapter used by E2E runs — so these tests never
/// touch the host's real task scheduler. No mocks — per test-rules.md
/// Tier 3 constraint.
#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, NaiveDateTime};
use folioneer_lib::context::asset::{DatedClose, DatedSplitFactor, PriceProvider, Quote};
use folioneer_lib::context::currency::{CurrencyRateSource, EurSnapshot, RateHistoryProvider};
use folioneer_lib::shared::infrastructure::scheduler::NoopScheduler;
use folioneer_lib::use_cases::market_data::scheduled_fetch::{
    ScheduledFetchError, ScheduledFetchOrchestrator, ScheduledFetchOutcome,
    ScheduledFetchRepository, ScheduledFetchRun, SqliteScheduledFetchRepository,
};
use folioneer_lib::use_cases::market_data::shared::price_fetch_failures::{
    PriceFetchFailureReason, PriceFetchFailureRepository, SqlitePriceFetchFailureRepository,
};
use folioneer_lib::use_cases::market_data::shared::price_fetch_log::{
    PriceFetchLogRepository, SqlitePriceFetchLogRepository,
};
use portfolio::{Outside, Portfolio};

const TODAY: &str = "2026-06-10";

/// What the provider answers a symbol's daily closes with.
#[derive(Clone)]
enum Closes {
    /// One close of 100.00 today.
    One,
    /// One close the core refuses: a price of zero (MKT-021).
    Refused,
    /// The symbol is known, the window has no close.
    Empty,
    /// The provider has no data for the symbol.
    NoData,
    Unreachable,
}

/// The provider: what it answers each symbol, and what it was asked. Any other symbol is not
/// held, and asking for it fails the test.
#[derive(Default)]
struct Provider {
    closes: HashMap<&'static str, Closes>,
    splits: Vec<DatedSplitFactor>,
    /// The symbol whose split request fails.
    splits_unreachable: Option<&'static str>,
    asked: Mutex<Vec<(Instant, String, String, String)>>,
}

impl Provider {
    fn answering(closes: &[(&'static str, Closes)]) -> Self {
        Self {
            closes: closes.iter().cloned().collect(),
            ..Self::default()
        }
    }

    /// The windows asked for, each with its symbol.
    fn asked(&self) -> Vec<(String, String, String)> {
        let asked = self.asked.lock().expect("asked").clone();
        asked.into_iter().map(|(_, s, f, t)| (s, f, t)).collect()
    }
}

#[async_trait::async_trait]
impl PriceProvider for Provider {
    async fn fetch_price(&self, _symbol: &str) -> anyhow::Result<Option<Quote>> {
        Ok(None)
    }

    async fn fetch_daily_closes(
        &self,
        symbol: &str,
        from: jiff::civil::Date,
        to: jiff::civil::Date,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        let window = (
            Instant::now(),
            symbol.into(),
            from.to_string(),
            to.to_string(),
        );
        self.asked.lock().expect("asked").push(window);
        let close = |price: i64| DatedClose {
            date: day(TODAY),
            price,
        };
        match self.closes.get(symbol) {
            Some(Closes::One) => Ok(Some(vec![close(100_000_000)])),
            Some(Closes::Refused) => Ok(Some(vec![close(0)])),
            Some(Closes::Empty) => Ok(Some(vec![])),
            Some(Closes::NoData) => Ok(None),
            Some(Closes::Unreachable) => anyhow::bail!("network unreachable"),
            None => panic!("{symbol} is not held and must not be asked for"),
        }
    }

    async fn fetch_splits(
        &self,
        symbol: &str,
        _from: jiff::civil::Date,
    ) -> anyhow::Result<Vec<DatedSplitFactor>> {
        if self.splits_unreachable == Some(symbol) {
            anyhow::bail!("split request failed");
        }
        Ok(self.splits.clone())
    }
}

/// The dollar at 1.10 for a euro; the windows asked for are kept.
#[derive(Default)]
struct Rates(Mutex<Vec<(String, String)>>);

#[async_trait::async_trait]
impl RateHistoryProvider for Rates {
    async fn fetch_eur_range(
        &self,
        from: jiff::civil::Date,
        to: jiff::civil::Date,
    ) -> anyhow::Result<Vec<EurSnapshot>> {
        let window = (from.to_string(), to.to_string());
        self.0.lock().expect("windows").push(window);
        Ok(vec![EurSnapshot {
            date: day(TODAY),
            rates: HashMap::from([("USD".to_string(), 1_100_000)]),
            source: CurrencyRateSource::Frankfurter,
        }])
    }
}

/// This computer's daily download over a portfolio, on 2026-06-10 at 23:00 unless told
/// otherwise: after the default 22:15 trigger.
struct Download {
    portfolio: Portfolio,
    provider: Arc<Provider>,
    rates: Arc<Rates>,
    /// The asset held under each symbol.
    held: HashMap<&'static str, String>,
}

fn at(hour: u32) -> NaiveDateTime {
    let today: NaiveDate = TODAY.parse().expect("date");
    today.and_hms_opt(hour, 0, 0).expect("time")
}

impl Download {
    /// A dollar account holding 10 units of each symbol the provider answers, priced the day
    /// before, and nothing any more of CLOSED.
    async fn holding(provider: Provider) -> Self {
        let symbols: Vec<&str> = provider.closes.keys().copied().collect();
        let mut download = Self::of_nothing(provider).await;
        let p = &download.portfolio;
        let account = p.account("Broker", "USD").await;
        for symbol in symbols {
            let stock = p.stock(symbol, "USD").await;
            p.opened(&account, &stock, "2024-01-02", 10, 50).await;
            p.priced(&stock, "2026-06-09", 90.0).await;
            download.held.insert(symbol, stock);
        }
        let closed = p.stock("CLOSED", "USD").await;
        p.opened(&account, &closed, "2024-01-02", 10, 50).await;
        p.sold(&account, &closed, "2024-02-01", 10, 50).await;
        download
    }

    async fn of_nothing(provider: Provider) -> Self {
        let rates = Arc::new(Rates::default());
        Self {
            portfolio: Portfolio::reaching(Outside {
                rate_history: Some(Arc::clone(&rates) as _),
                ..Outside::default()
            })
            .await,
            provider: Arc::new(provider),
            rates,
            held: HashMap::new(),
        }
    }

    fn at(&self, now: NaiveDateTime) -> ScheduledFetchOrchestrator {
        let pool = &self.portfolio.pool;
        ScheduledFetchOrchestrator::new(
            Arc::clone(&self.portfolio.services.account_service),
            Arc::clone(&self.portfolio.services.asset_service) as _,
            Arc::clone(&self.provider) as _,
            Arc::clone(&self.portfolio.services.currency_service),
            Arc::new(self.runs()),
            Arc::new(NoopScheduler),
            Arc::new(move || now),
        )
        .with_fetch_log(Arc::new(SqlitePriceFetchLogRepository::new(pool.clone())))
        .with_fetch_failures(Arc::new(self.failures()))
    }

    /// Runs the download: its outcome, then how many assets it updated and skipped.
    async fn run(&self) -> (ScheduledFetchOutcome, u32, u32) {
        let run = self.at(at(23)).run_scheduled_fetch().await.expect("a run");
        let recorded = self.runs().last_run().await.expect("runs");
        assert_eq!(recorded.as_ref(), Some(&run), "SPF-050 — every run is kept");
        (run.outcome, run.updated_count, run.skipped_count)
    }

    fn runs(&self) -> SqliteScheduledFetchRepository {
        SqliteScheduledFetchRepository::new(self.portfolio.pool.clone())
    }

    fn failures(&self) -> SqlitePriceFetchFailureRepository {
        SqlitePriceFetchFailureRepository::new(self.portfolio.pool.clone())
    }

    /// A run that succeeded on `day`, at its trigger.
    async fn succeeded_on(&self, day: &str) {
        let run = ScheduledFetchRun::new(
            format!("{day}T22:15:00"),
            day.to_string(),
            ScheduledFetchOutcome::Succeeded,
            3,
            0,
        );
        self.runs().record_run(run).await.expect("recorded");
    }

    /// Why each asset was left without a price, by its symbol.
    async fn reasons(&self) -> HashMap<&'static str, PriceFetchFailureReason> {
        let failures = self.failures().all().await.expect("failures");
        let symbol_of = |asset: &str| {
            let found = self.held.iter().find(|(_, held)| *held == asset);
            *found.expect("a held asset").0
        };
        failures
            .iter()
            .map(|failure| (symbol_of(&failure.asset_id), failure.reason))
            .collect()
    }

    /// The moment of the last fetch this computer keeps (MKT-201).
    async fn last_fetch(&self) -> Option<String> {
        let log = SqlitePriceFetchLogRepository::new(self.portfolio.pool.clone());
        log.last_completed_at().await.expect("log")
    }

    fn rate_windows(&self) -> Vec<(String, String)> {
        self.rates.0.lock().expect("windows").clone()
    }
}

/// The download of an empty portfolio.
async fn build_orchestrator() -> ScheduledFetchOrchestrator {
    Download::of_nothing(Provider::default()).await.at(at(23))
}

// -------------------------------------------------------------------------
// configure_scheduled_fetch — happy path + error propagation
// -------------------------------------------------------------------------

/// SPF-011/012 — configuring the daily download end-to-end registers with the
/// (noop) OS scheduler, persists the configuration, and the persisted value
/// is readable back through `status()`.
#[tokio::test]
async fn configure_scheduled_fetch_end_to_end_persists_and_status_reflects_it() {
    let orchestrator = build_orchestrator().await;

    orchestrator
        .configure(true, "19:00".to_string())
        .await
        .expect("configure must succeed end-to-end");

    let status = orchestrator.status().await.expect("status must succeed");
    assert!(status.configuration.enabled);
    assert_eq!(status.configuration.trigger_time, "19:00");
}

/// SPF-019 — an invalid trigger time propagates as `InvalidTriggerTime`
/// through the full stack, and the stored configuration is left unchanged.
#[tokio::test]
async fn configure_scheduled_fetch_invalid_trigger_time_propagates() {
    let orchestrator = build_orchestrator().await;

    let err = orchestrator
        .configure(true, "24:00".to_string())
        .await
        .expect_err("a malformed trigger time must be rejected");
    assert!(
        matches!(err, ScheduledFetchError::InvalidTriggerTime),
        "expected InvalidTriggerTime, got: {err:?}"
    );

    let status = orchestrator.status().await.expect("status must succeed");
    assert!(
        !status.configuration.enabled,
        "the rejected configuration must not have been persisted (SPF-013)"
    );
}

// -------------------------------------------------------------------------
// get_scheduled_fetch_status — happy path
// -------------------------------------------------------------------------

/// SPF-052 — on a fresh install, status returns the migration-seeded default
/// configuration (disabled, 22:15) and `last_run = None`.
#[tokio::test]
async fn get_scheduled_fetch_status_returns_defaults_on_fresh_install() {
    let orchestrator = build_orchestrator().await;

    let status = orchestrator.status().await.expect("status must succeed");
    assert!(!status.configuration.enabled);
    assert_eq!(status.configuration.trigger_time, "22:15");
    assert!(status.last_run.is_none());
}

// -------------------------------------------------------------------------
// run_scheduled_fetch — the internal run pipeline (no Tauri command; SPF-021+)
// -------------------------------------------------------------------------

/// SPF-042/050 — with no accounts/holdings in the database, the scheduled run
/// records a quiet `Succeeded` run with zero updates and zero skips.
#[tokio::test]
async fn run_scheduled_fetch_records_a_run_for_empty_scope_end_to_end() {
    let orchestrator = build_orchestrator().await;

    let run = orchestrator
        .run_scheduled_fetch()
        .await
        .expect("a run must always be produced (SPF-050)");

    assert_eq!(run.updated_count, 0);
    assert_eq!(run.skipped_count, 0);

    let status = orchestrator.status().await.expect("status must succeed");
    assert!(
        status.last_run.is_some(),
        "the run must be persisted and visible via status (SPF-052)"
    );
}

// SPF-021 — a trigger already settled is not run again: nothing is asked, the run says so.
#[tokio::test]
async fn spf_021_a_trigger_already_settled_is_not_run_again() {
    let download = Download::holding(Provider::answering(&[("ACM", Closes::One)])).await;
    assert_eq!(
        download.run().await,
        (ScheduledFetchOutcome::Succeeded, 1, 0)
    );
    let (asked, rates) = (download.provider.asked(), download.rate_windows());
    assert_eq!(
        download.run().await,
        (ScheduledFetchOutcome::SkippedAlreadyRun, 0, 0)
    );
    assert_eq!(download.provider.asked(), asked);
    assert_eq!(download.rate_windows(), rates);
}

// SPF-022 — several missed days are one run, which settles the latest pending trigger: the day
// before, as today's 22:15 has not passed yet.
#[tokio::test]
async fn spf_022_a_catch_up_settles_only_the_latest_pending_trigger() {
    let download = Download::of_nothing(Provider::default()).await;
    download.succeeded_on("2026-06-05").await;
    let run = download.at(at(20)).run_scheduled_fetch().await;
    let run = run.expect("a run");
    assert_eq!(run.trigger_date, "2026-06-09");
}

// #729 / SPF-033 — the day before's run may have found a session still open, dated that day
// or, east of the market, the day before: this run asks from the day before it. SPF-031 —
// with no run before, it asks for 30 days.
#[tokio::test]
async fn spf_033_a_run_asks_again_for_the_day_the_last_run_could_not_finish() {
    for (last_success, from) in [(Some("2026-06-09"), "2026-06-08"), (None, "2026-05-11")] {
        let download = Download::holding(Provider::answering(&[("ACM", Closes::One)])).await;
        if let Some(day) = last_success {
            download.succeeded_on(day).await;
        }
        download.run().await;
        assert_eq!(
            download.provider.asked(),
            [("ACM".to_string(), from.to_string(), TODAY.to_string())]
        );
    }
}

// SPF-039 (#489, #921), SPF-042, SPF-050 — the rates are refreshed whatever the prices did: with
// nothing held, and with accounts that cannot be read, whose run is recorded as failed.
#[tokio::test]
async fn spf_039_the_rates_are_refreshed_whatever_the_prices_did() {
    let window = [("2026-05-11".to_string(), TODAY.to_string())];
    let download = Download::of_nothing(Provider::default()).await;
    download.portfolio.account("Broker", "USD").await;
    assert_eq!(
        download.run().await,
        (ScheduledFetchOutcome::Succeeded, 0, 0)
    );
    assert_eq!(download.rate_windows(), window);

    let unreadable = Download::of_nothing(Provider::default()).await;
    let currencies = &unreadable.portfolio.services.currency_service;
    currencies
        .declare_currency_pair("USD".into(), "EUR".into())
        .await
        .expect("pair");
    unreadable.portfolio.damaged("accounts").await;
    assert_eq!(
        unreadable.run().await,
        (ScheduledFetchOutcome::Failed, 0, 0)
    );
    assert_eq!(unreadable.rate_windows(), window);
}

// SPF-051 — a provider out of reach for every asset is tried three times, waiting longer before
// each retry (half a second then a second: the code's figures), then the run has failed. Its
// rates are refreshed all the same (SPF-039, #489), each asset's reason is the provider out of
// reach (MKT-220), and no fetch is kept (MKT-201).
#[tokio::test]
async fn spf_051_an_unreachable_provider_is_tried_three_times() {
    let download = Download::holding(Provider::answering(&[("DOWN", Closes::Unreachable)])).await;
    assert_eq!(download.run().await, (ScheduledFetchOutcome::Failed, 0, 0));

    let asked = download.provider.asked.lock().expect("asked").clone();
    let waits: Vec<Duration> = asked.windows(2).map(|two| two[1].0 - two[0].0).collect();
    assert_eq!(waits.len(), 2, "three attempts");
    assert!(waits[0] >= Duration::from_millis(500), "{waits:?}");
    assert!(waits[1] >= Duration::from_millis(1_000), "{waits:?}");
    assert_eq!(download.rate_windows().len(), 1);
    assert_eq!(
        download.reasons().await,
        HashMap::from([("DOWN", PriceFetchFailureReason::ProviderUnreachable)])
    );
    assert_eq!(download.last_fetch().await, None);
}

// SPF-041 — a sweep counts one updated asset per asset whose closes were recorded, and one
// skipped asset per asset with no data, a write that failed, a provider error or closes all
// refused (MKT-021). SPF-032A (#489) — an empty answer is neither. SPF-040 — a position no longer
// held is not asked for. MKT-220 — why each asset was not priced is kept, and forgotten once it
// is; an empty answer leaves the reason as it was. MKT-201 — the run's moment is a fetch.
#[tokio::test]
async fn spf_041_a_sweep_counts_its_updated_and_its_skipped_assets() {
    let download = Download::holding(Provider::answering(&[
        ("UPDATED", Closes::One),
        ("WRITEFAIL", Closes::One),
        ("REFUSED", Closes::Refused),
        ("NODATA", Closes::NoData),
        ("EMPTY", Closes::Empty),
        ("DOWN", Closes::Unreachable),
    ]))
    .await;
    for symbol in ["UPDATED", "EMPTY"] {
        let reason = PriceFetchFailureReason::ProviderUnreachable;
        let kept = download.failures();
        kept.record(&download.held[symbol], reason, at(8))
            .await
            .expect("an earlier reason");
    }
    let p = &download.portfolio;
    p.unwritable("asset_prices", &download.held["WRITEFAIL"])
        .await;

    assert_eq!(
        download.run().await,
        (ScheduledFetchOutcome::Succeeded, 1, 4)
    );
    assert_eq!(
        p.price_days(&download.held["UPDATED"]).await,
        ["2026-06-09", TODAY]
    );
    assert_eq!(
        download.reasons().await,
        HashMap::from([
            ("WRITEFAIL", PriceFetchFailureReason::NotSaved),
            ("REFUSED", PriceFetchFailureReason::NotSaved),
            ("NODATA", PriceFetchFailureReason::NoData),
            ("EMPTY", PriceFetchFailureReason::ProviderUnreachable),
            ("DOWN", PriceFetchFailureReason::ProviderUnreachable),
        ])
    );
    assert_eq!(
        download.last_fetch().await.as_deref(),
        Some("2026-06-10T23:00:00")
    );
}

// SPF-032A/B (owner, 2026-11-22, #917) — a known symbol served no close counts nothing while its
// latest price is under 7 days old (a weekend, a holiday) or cannot be read; from 7 days, or
// with no price at all, the provider has stopped quoting it: skipped, its reason no data.
#[tokio::test]
async fn spf_032a_a_week_without_a_price_skips_the_asset() {
    let priced_on = [
        ("RECENT", Some("2026-06-04")),
        ("STOPPED", Some("2026-06-03")),
        ("UNPRICED", None),
    ];
    let mut download = Download::of_nothing(Provider::answering(
        &priced_on.map(|(symbol, _)| (symbol, Closes::Empty)),
    ))
    .await;
    let p = &download.portfolio;
    let account = p.account("Broker", "USD").await;
    for (symbol, day) in priced_on {
        let stock = p.stock(symbol, "USD").await;
        p.opened(&account, &stock, "2024-01-02", 10, 50).await;
        if let Some(day) = day {
            p.priced(&stock, day, 90.0).await;
        }
        download.held.insert(symbol, stock);
    }
    assert_eq!(
        download.run().await,
        (ScheduledFetchOutcome::Succeeded, 0, 2)
    );
    let no_data = PriceFetchFailureReason::NoData;
    assert_eq!(
        download.reasons().await,
        HashMap::from([("STOPPED", no_data), ("UNPRICED", no_data)])
    );

    let unreadable = Download::holding(Provider::answering(&[("ACM", Closes::Empty)])).await;
    unreadable.portfolio.damaged("asset_prices").await;
    assert_eq!(
        unreadable.run().await,
        (ScheduledFetchOutcome::Succeeded, 0, 0)
    );
}

// MKT-230 (#609) — the splits reported over the window are kept, with a close or without one;
// SPF-032A (#489) — an asset without a close is neither updated nor skipped.
#[tokio::test]
async fn mkt_230_a_run_keeps_the_splits_with_or_without_a_close() {
    for (closes, updated) in [(Closes::One, 1), (Closes::Empty, 0)] {
        let download = Download::holding(Provider {
            splits: vec![DatedSplitFactor {
                date: day("2026-06-02"),
                new: 2,
                old: 1,
            }],
            ..Provider::answering(&[("ACM", closes)])
        })
        .await;
        assert_eq!(
            download.run().await,
            (ScheduledFetchOutcome::Succeeded, updated, 0)
        );
        let assets = &download.portfolio.services.asset_service;
        let splits = assets.reported_splits(&download.held["ACM"]).await;
        let splits = splits.expect("splits");
        assert_eq!(splits.len(), 1);
    }
}

// MKT-230 / MKT-193B (#529, #609), MKT-232 — splits that cannot be fetched or kept skip the asset
// as a failed close does, with a close or without one: nothing of it is recorded, the others
// are priced.
#[tokio::test]
async fn mkt_230_a_split_reading_that_fails_skips_the_asset() {
    for (closes, unreachable) in [
        (Closes::One, true),
        (Closes::Empty, true),
        (Closes::One, false),
    ] {
        let download = Download::holding(Provider {
            splits: vec![DatedSplitFactor {
                date: day("2026-06-02"),
                new: 2,
                old: 1,
            }],
            splits_unreachable: unreachable.then_some("FAILING"),
            ..Provider::answering(&[("UPDATED", Closes::One), ("FAILING", closes)])
        })
        .await;
        let failing = &download.held["FAILING"];
        if !unreachable {
            let p = &download.portfolio;
            p.unwritable("reported_splits", failing).await;
        }
        assert_eq!(
            download.run().await,
            (ScheduledFetchOutcome::Succeeded, 1, 1)
        );
        assert_eq!(
            download.portfolio.price_days(failing).await,
            ["2026-06-09"],
            "no close of the skipped asset is recorded"
        );
    }
}

// MKT-201 — a run that updated nothing leaves the last fetch as it was: nothing held, accounts
// that cannot be read, a trigger already settled.
#[tokio::test]
async fn mkt_201_a_run_that_updated_nothing_is_not_a_fetch() {
    let download = Download::of_nothing(Provider::default()).await;
    assert_eq!(download.run().await.0, ScheduledFetchOutcome::Succeeded);
    assert_eq!(
        download.run().await.0,
        ScheduledFetchOutcome::SkippedAlreadyRun
    );
    assert_eq!(download.last_fetch().await, None);

    let unreadable = Download::of_nothing(Provider::default()).await;
    unreadable.portfolio.damaged("accounts").await;
    assert_eq!(unreadable.run().await.0, ScheduledFetchOutcome::Failed);
    assert_eq!(unreadable.last_fetch().await, None);
}
