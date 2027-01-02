//! MKT-123 — a crypto asset is asked for as its pair by the refresh, the price history and the
//! scheduled download (scenarios MKT-S14, MKT-S15 and MKT-S16), through the public API on a
//! real in-memory SQLite.

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use std::sync::Arc;
use std::time::Duration;

use day::day;
use folioneer_lib::context::asset::{DatedClose, PriceProvider, Quote, SqliteAssetPriceRepository};
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::infrastructure::scheduler::NoopScheduler;
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
};
use folioneer_lib::use_cases::market_data::price_history_backfill::PriceHistoryBackfillUseCase;
use folioneer_lib::use_cases::market_data::scheduled_fetch::{
    ScheduledFetchOrchestrator, SqliteScheduledFetchRepository,
};
use jiff::civil::Date;
use portfolio::{Outside, Portfolio};

const TODAY: &str = "2026-06-10";
const YESTERDAY: &str = "2026-06-09";
const ONE_BITCOIN: i64 = 44_000_000_000;

/// Yahoo, which knows a fund called `BTC` at 20 dollars, and bitcoin in euros and in dollars;
/// the day of bitcoin is not over, so its last close is yesterday's.
struct Yahoo;

fn price_of(symbol: &str) -> Option<i64> {
    match symbol {
        "BTC" => Some(20_000_000),
        "BTC-EUR" => Some(ONE_BITCOIN),
        "BTC-USD" => Some(50_000_000_000),
        _ => None,
    }
}

#[async_trait::async_trait]
impl PriceProvider for Yahoo {
    async fn fetch_price(&self, symbol: &str) -> anyhow::Result<Option<Quote>> {
        Ok(price_of(symbol).map(|price| Quote { price, date: None }))
    }

    async fn fetch_daily_closes(
        &self,
        symbol: &str,
        from: Date,
        to: Date,
    ) -> anyhow::Result<Option<Vec<DatedClose>>> {
        let closes = |price| {
            [day("2026-06-08"), day(YESTERDAY)]
                .into_iter()
                .filter(|date| *date >= from && *date <= to)
                .map(|date| DatedClose { date, price })
                .collect()
        };
        Ok(price_of(symbol).map(closes))
    }
}

/// An account in euros holding one bitcoin, entered under `symbol`, since 2026-06-08.
struct Holder {
    portfolio: Portfolio,
    bus: Arc<SideEffectEventBus>,
    account: String,
    bitcoin: String,
}

impl Holder {
    async fn of(symbol: &str) -> Self {
        let bus = Arc::new(SideEffectEventBus::new());
        let portfolio = Portfolio::reaching(Outside {
            bus: Some(Arc::clone(&bus)),
            ..Outside::default()
        })
        .await;
        let account = portfolio.account("Wallet", "EUR").await;
        let bitcoin = portfolio.crypto(symbol, "EUR").await;
        portfolio
            .opened(&account, &bitcoin, "2026-06-08", 1, 40_000)
            .await;
        Self {
            portfolio,
            bus,
            account,
            bitcoin,
        }
    }

    /// Refreshes the prices; the assets listed as not updated.
    async fn refresh(&self) -> Vec<String> {
        let services = &self.portfolio.services;
        let dispatcher = Arc::new(Dispatcher::new(
            Arc::new(Yahoo),
            Arc::new(SqliteAssetPriceRepository::new(self.portfolio.pool.clone())),
            Arc::clone(&self.bus),
            Arc::new(|| day(TODAY)),
        ));
        let use_case = AssetPriceFetchUseCase::new(
            Arc::clone(&services.account_service),
            Arc::clone(&services.asset_service) as _,
            Arc::new(FetchGuard::new()),
            dispatcher,
            Arc::clone(&services.currency_service),
        );
        let mut events = self.bus.subscribe();
        use_case
            .fetch_all(FetchTrigger::Manual)
            .await
            .expect("dispatched");
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let event = events.next().await.expect("bus open");
                if let Event::AssetPriceFetchCompleted { unpriced, .. } = event {
                    return unpriced.into_iter().map(|asset| asset.asset_id).collect();
                }
            }
        })
        .await
        .expect("the fetch ends")
    }

    /// Every price of the bitcoin, with its day, the first first.
    async fn prices(&self) -> Vec<(String, i64)> {
        let assets = &self.portfolio.services.asset_service;
        let prices = assets.get_asset_prices(&self.bitcoin).await;
        let mut prices: Vec<(String, i64)> = prices
            .expect("prices")
            .into_iter()
            .map(|price| (price.date.to_string(), price.price))
            .collect();
        prices.sort();
        prices
    }
}

fn at_one_bitcoin(days: &[&str]) -> Vec<(String, i64)> {
    days.iter()
        .map(|day| (day.to_string(), ONE_BITCOIN))
        .collect()
}

// MKT-S14 — bitcoin entered as `BTC`: today's price and the price history are bitcoin's, never
// those of the fund of the same name.
#[tokio::test]
async fn mkt_s14_bitcoin_never_gets_the_price_of_a_fund_of_the_same_name() {
    let nora = Holder::of("BTC").await;

    assert_eq!(nora.refresh().await, Vec::<String>::new());
    assert_eq!(nora.prices().await, at_one_bitcoin(&[TODAY]));

    let services = &nora.portfolio.services;
    PriceHistoryBackfillUseCase::new(
        Arc::clone(&services.account_service),
        Arc::clone(&services.asset_service) as _,
        Arc::new(Yahoo),
        Arc::new(|| day(TODAY)),
    )
    .backfill(&nora.account, &nora.bitcoin)
    .await
    .expect("filled");
    assert_eq!(
        nora.prices().await,
        at_one_bitcoin(&["2026-06-08", YESTERDAY, TODAY])
    );
}

// MKT-S15 — whether bitcoin was entered as its pair or as `BTC`, the scheduled download records
// its last complete day.
#[tokio::test]
async fn mkt_s15_the_scheduled_download_records_bitcoin_s_close_of_the_day_before() {
    for symbol in ["BTC-EUR", "BTC"] {
        let karim = Holder::of(symbol).await;
        let services = &karim.portfolio.services;
        let run = ScheduledFetchOrchestrator::new(
            Arc::clone(&services.account_service),
            Arc::clone(&services.asset_service) as _,
            Arc::new(Yahoo),
            Arc::clone(&services.currency_service),
            Arc::new(SqliteScheduledFetchRepository::new(
                karim.portfolio.pool.clone(),
            )),
            Arc::new(NoopScheduler),
            Arc::new(|| day(TODAY).at(22, 15, 0, 0)),
        )
        .run_scheduled_fetch()
        .await
        .expect("a run");
        assert_eq!((run.updated_count, run.skipped_count), (1, 0), "{symbol}");
        let last = karim.prices().await.pop();
        assert_eq!(last, at_one_bitcoin(&[YESTERDAY]).pop(), "{symbol}");
    }
}

// MKT-S16 — bitcoin in euros entered as `BTC-USD`: listed as not updated, its price kept; a
// price in dollars is never recorded as euros.
#[tokio::test]
async fn mkt_s16_a_pair_in_another_currency_is_not_updated() {
    let julie = Holder::of("BTC-USD").await;
    julie
        .portfolio
        .priced(&julie.bitcoin, YESTERDAY, 43_000.0)
        .await;

    assert_eq!(julie.refresh().await, std::slice::from_ref(&julie.bitcoin));
    assert_eq!(
        julie.prices().await,
        [(YESTERDAY.to_string(), 43_000_000_000)]
    );
}
