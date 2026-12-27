//! PFL-051C — what the prices and the rates are fetched for: what every profile holds, whichever
//! is in use. The movement report keeps to the profile in use.
//!
//! Exercises the full stack through the container the application is wired with, over real
//! in-memory SQLite, with invented providers. The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use folioneer_lib::context::account::EntryDate;
use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use day::day;
use folioneer_lib::context::asset::{
    AssetClass, CreateAssetDTO, DatedClose, PriceProvider, Quote, SqliteAssetPriceRepository,
    SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyRateSource, EurSnapshot, RateHistoryProvider, RateProvider,
};
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::shared::infrastructure::container::AppContainer;
use folioneer_lib::shared::infrastructure::scheduler::NoopScheduler;
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
};
use folioneer_lib::use_cases::market_data::rate_history_backfill::RateHistoryBackfillUseCase;
use folioneer_lib::use_cases::market_data::rate_refresh::RateRefreshUseCase;
use folioneer_lib::use_cases::market_data::scheduled_fetch::{
    ScheduledFetchOrchestrator, SqliteScheduledFetchRepository,
};

const TODAY: &str = "2026-06-10";

/// Every asset at 120.00 on the day asked.
struct Prices;

#[async_trait::async_trait]
impl PriceProvider for Prices {
    async fn fetch_price(&self, _symbol: &str) -> anyhow::Result<Option<Quote>> {
        Ok(Some(Quote {
            price: 120_000_000,
            date: Some(day(TODAY)),
        }))
    }

    async fn fetch_daily_closes(
        &self,
        _symbol: &str,
        _from: jiff::civil::Date,
        _to: jiff::civil::Date,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        Ok(Some(vec![DatedClose {
            date: day(TODAY),
            price: 120_000_000,
        }]))
    }
}

/// The dollar at 1.10 for a euro on the first day asked.
struct Rates;

fn dollar_on(date: &str) -> EurSnapshot {
    EurSnapshot {
        date: day(date),
        rates: HashMap::from([("USD".to_string(), 1_100_000)]),
        source: CurrencyRateSource::Frankfurter,
    }
}

#[async_trait::async_trait]
impl RateProvider for Rates {
    async fn fetch_eur_snapshot(&self) -> anyhow::Result<EurSnapshot> {
        Ok(dollar_on(TODAY))
    }
}

#[async_trait::async_trait]
impl RateHistoryProvider for Rates {
    async fn fetch_eur_range(
        &self,
        from: jiff::civil::Date,
        _to: jiff::civil::Date,
    ) -> anyhow::Result<Vec<EurSnapshot>> {
        Ok(vec![dollar_on(&from.to_string())])
    }
}

/// The profile in use holds Acme, in euros, since 2025; Parents holds Bolt, in dollars, since
/// 2024.
struct Ctx {
    services: AppContainer,
    pool: sqlx::SqlitePool,
    bus: Arc<SideEffectEventBus>,
    mine: String,
    acme: String,
    bolt: String,
}

impl Ctx {
    async fn new() -> Self {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("test pool");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let bus = Arc::new(SideEffectEventBus::new());
        let services = AppContainer::build(
            pool.clone(),
            Some(Arc::new(Rates)),
            Some(Arc::new(Rates)),
            Some(Arc::clone(&bus)),
        );
        let (mine, acme) = held(&services, "ACME", "EUR", "2025-01-02").await;
        let (theirs, bolt) = held(&services, "BOLT", "USD", "2024-01-02").await;
        let parents = services
            .profile_service
            .create("Parents")
            .await
            .expect("profile")
            .id;
        services
            .account_service
            .move_to_profile(&theirs, &parents)
            .await
            .expect("moved");
        Self {
            services,
            pool,
            bus,
            mine,
            acme,
            bolt,
        }
    }

    async fn priced_on(&self, asset_id: &str) -> Vec<String> {
        self.services
            .asset_service
            .get_asset_prices(asset_id)
            .await
            .expect("prices")
            .into_iter()
            .map(|price| price.date.to_string())
            .collect()
    }

    async fn pairs(&self) -> Vec<String> {
        self.services
            .currency_service
            .list_currency_pairs()
            .await
            .expect("pairs")
            .into_iter()
            .map(|pair| format!("{}/{}", pair.from_currency, pair.to_currency))
            .collect()
    }
}

/// An account holding 10 units of a new asset since `since`: their ids.
async fn held(
    services: &AppContainer,
    symbol: &str,
    currency: &str,
    since: &str,
) -> (String, String) {
    let asset = services
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: symbol.to_string(),
            reference: symbol.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id;
    let account = services
        .account_service
        .create(symbol.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    services
        .account_service
        .open_holding(
            &account,
            asset.clone(),
            EntryDate::on_the_day(day(since)),
            from_surface(10_000_000),
            1_000_000_000,
            1_000_000,
        )
        .await
        .expect("opening balance");
    (account, asset)
}

// PFL-S4 / PFL-051C — a refresh prices what the profile that is not in use holds too; its
// movement report reads the profile in use alone (PMV-030).
#[tokio::test]
async fn pfl_051c_a_price_refresh_serves_every_profile() {
    let ctx = Ctx::new().await;
    let refresh = AssetPriceFetchUseCase::new(
        Arc::clone(&ctx.services.account_service),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::new(FetchGuard::new()),
        Arc::new(Dispatcher::new(
            Arc::new(Prices),
            Arc::new(SqliteAssetPriceRepository::new(ctx.pool.clone())),
            Arc::clone(&ctx.bus),
            Arc::new(|| TODAY.parse::<NaiveDate>().expect("date")),
        )),
        Arc::clone(&ctx.services.currency_service),
    );
    let mut events = ctx.bus.subscribe();
    refresh
        .fetch_all(FetchTrigger::Manual)
        .await
        .expect("dispatched");
    let movement = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Event::AssetPriceFetchCompleted { movement, .. } =
                events.next().await.expect("an open bus")
            {
                return movement;
            }
        }
    })
    .await
    .expect("completed")
    .expect("a report");

    assert_eq!(ctx.priced_on(&ctx.acme).await, [TODAY]);
    assert_eq!(ctx.priced_on(&ctx.bolt).await, [TODAY]);
    let reported: Vec<&str> = movement
        .rows
        .iter()
        .map(|row| row.account_id.as_str())
        .collect();
    assert_eq!(reported, [ctx.mine.as_str()]);
}

// PFL-051C — the scheduled download prices what every profile holds, and follows their pairs.
#[tokio::test]
async fn pfl_051c_the_scheduled_download_serves_every_profile() {
    let ctx = Ctx::new().await;
    let now = TODAY
        .parse::<NaiveDate>()
        .expect("date")
        .and_hms_opt(23, 0, 0)
        .expect("time");
    let run = ScheduledFetchOrchestrator::new(
        Arc::clone(&ctx.services.account_service),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::new(Prices),
        Arc::clone(&ctx.services.currency_service),
        Arc::new(SqliteScheduledFetchRepository::new(ctx.pool.clone())),
        Arc::new(NoopScheduler),
        Arc::new(move || now),
    )
    .run_scheduled_fetch()
    .await
    .expect("run");
    assert_eq!((run.updated_count, run.skipped_count), (2, 0));
    assert_eq!(ctx.pairs().await, ["USD/EUR"]);
}

// PFL-051C — the rates followed are those of what every profile holds.
#[tokio::test]
async fn pfl_051c_a_rate_refresh_serves_every_profile() {
    let ctx = Ctx::new().await;
    RateRefreshUseCase::new(
        Arc::clone(&ctx.services.account_service),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .refresh()
    .await
    .expect("refreshed");
    assert_eq!(ctx.pairs().await, ["USD/EUR"]);
}

// PFL-051C / FXR-111 — the rate history starts a week before the earliest transaction of any
// profile.
#[tokio::test]
async fn pfl_051c_the_rate_history_serves_every_profile() {
    let ctx = Ctx::new().await;
    RateHistoryBackfillUseCase::new(
        Arc::clone(&ctx.services.account_service),
        Arc::clone(&ctx.services.asset_service) as _,
        Arc::clone(&ctx.services.currency_service),
    )
    .backfill()
    .await
    .expect("backfilled");
    let first: (String,) = sqlx::query_as("SELECT MIN(date) FROM currency_rates")
        .fetch_one(&ctx.pool)
        .await
        .expect("a rate");
    assert_eq!(first.0, "2023-12-26");
}
