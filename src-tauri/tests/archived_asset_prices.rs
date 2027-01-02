//! An archived asset bought again: the window's fetches price it, a price typed by hand is
//! refused (AST-006, AST-044, AST-S12).
//! Its prices are read, and its price can be set to be typed by hand (MKT-070A, MKT-150).
//! The scheduled fetch is in `scheduled_fetch_crud.rs`.

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::context::asset::{AssetError, PriceProvider, Quote, SqliteAssetPriceRepository};
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    AssetPriceFetchUseCase, FetchAllAssetPricesError, FetchGuard, FetchPriceTask, FetchTrigger,
};
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use portfolio::{Outside, Portfolio};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

const EURO: i64 = 1_000_000;
const TODAY: &str = "2026-06-10";

/// Gives 52.00 for Ardent, and is asked for nothing else.
struct Provider;

#[async_trait::async_trait]
impl PriceProvider for Provider {
    async fn fetch_price(&self, symbol: &str) -> anyhow::Result<Option<Quote>> {
        assert_eq!(symbol, "ARDENT");
        Ok(Some(Quote {
            price: 52 * EURO,
            date: None,
        }))
    }
}

/// Ardent, archived, then 10 bought at 50.00 €.
struct BoughtWhileArchived {
    p: Portfolio,
    bus: Arc<SideEffectEventBus>,
    account: String,
    ardent: String,
}

impl BoughtWhileArchived {
    async fn new() -> Self {
        let bus = Arc::new(SideEffectEventBus::new());
        let p = Portfolio::reaching(Outside {
            bus: Some(Arc::clone(&bus)),
            ..Outside::default()
        })
        .await;
        let assets = &p.services.asset_service;
        assets.seed_cash_asset("EUR").await.expect("the cash line");
        let account = p.account("Broker", "EUR").await;
        let ardent = p.stock("ARDENT", "EUR").await;
        assets.archive_asset(&ardent).await.expect("archived");
        p.bought(&account, &ardent, "2026-06-01", 10, 50).await;
        Self {
            p,
            bus,
            account,
            ardent,
        }
    }

    fn prices(&self) -> AssetPriceFetchUseCase {
        AssetPriceFetchUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::new(FetchGuard::new()),
            Arc::new(Dispatcher::new(
                Arc::new(Provider),
                Arc::new(SqliteAssetPriceRepository::new(self.p.pool.clone())),
                Arc::clone(&self.bus),
                Arc::new(|| day(TODAY)),
            )),
            Arc::clone(&self.p.services.currency_service),
        )
    }

    /// Runs `fetch` to its end.
    async fn fetched<E: std::fmt::Debug>(&self, fetch: impl Future<Output = Result<(), E>>) {
        let mut told = self.bus.subscribe();
        fetch.await.expect("a fetch");
        let end = async {
            while !matches!(
                told.next().await,
                Some(Event::AssetPriceFetchCompleted { .. })
            ) {}
        };
        tokio::time::timeout(Duration::from_secs(5), end)
            .await
            .expect("the fetch ends");
    }

    /// What Ardent is worth in the account.
    async fn value(&self) -> Option<i64> {
        let page = AccountDetailsUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        );
        let read = page.get_account_details(&self.account, Some(day(TODAY)));
        let lines = read.await.expect("the account's page").holdings;
        let line = lines.iter().find(|line| line.asset_id == self.ardent);
        line.expect("Ardent is held").current_value
    }
}

#[tokio::test]
async fn ast_s12_an_asset_bought_while_archived_is_priced_by_the_refresh_and_not_by_hand() {
    let held = BoughtWhileArchived::new().await;
    let prices = held.prices();
    held.fetched(prices.fetch_for_account(&held.account)).await;
    let assets = &held.p.services.asset_service;
    let typed = assets
        .record_asset_price(&held.ardent, day(TODAY), 60.0)
        .await;
    assert!(matches!(typed, Err(AssetError::Archived)), "{typed:?}");
    assert_eq!(held.value().await, Some(520 * EURO));
}

#[tokio::test]
async fn mkt_122_the_fetch_of_every_account_prices_an_asset_bought_while_archived() {
    let held = BoughtWhileArchived::new().await;
    let prices = held.prices();
    held.fetched(prices.fetch_all(FetchTrigger::Launch)).await;
    assert_eq!(held.value().await, Some(520 * EURO));
}

// MKT-S19 — an archived asset's prices are read, none changed until it is unarchived.
#[tokio::test]
async fn mkt_s19_an_archived_assets_prices_are_read_and_corrected_once_unarchived() {
    let p = Portfolio::new().await;
    let ardent = p.stock("ARDENT", "EUR").await;
    p.priced(&ardent, TODAY, 60.0).await;
    let assets = &p.services.asset_service;
    assets.archive_asset(&ardent).await.expect("archived");

    let read = assets.get_asset_prices(&ardent).await.expect("readable");
    assert_eq!(read.len(), 1);
    let corrected = || assets.update_asset_price(&ardent, day(TODAY), day(TODAY), 50.0);
    let refused = corrected().await;
    assert!(matches!(refused, Err(AssetError::Archived)), "{refused:?}");
    let deleted = assets.delete_asset_price(&ardent, day(TODAY)).await;
    assert!(matches!(deleted, Err(AssetError::Archived)), "{deleted:?}");

    assets.unarchive_asset(&ardent).await.expect("unarchived");
    corrected().await.expect("corrected");
    let read = assets.get_asset_prices(&ardent).await.expect("readable");
    assert_eq!(read[0].price, 50 * EURO);
}

// MKT-S20 — the price is set to be typed by hand while the asset is archived, and corrected once
// it is unarchived.
#[tokio::test]
async fn mkt_s20_a_price_corrected_by_hand_stays_after_the_refresh() {
    let held = BoughtWhileArchived::new().await;
    let prices = held.prices();
    held.fetched(prices.fetch_for_account(&held.account)).await;
    assert_eq!(held.value().await, Some(520 * EURO));

    let assets = &held.p.services.asset_service;
    let by_hand = assets.block_price_refresh(&held.ardent).await;
    by_hand.expect("typed by hand");
    assets
        .unarchive_asset(&held.ardent)
        .await
        .expect("unarchived");
    held.p.priced(&held.ardent, TODAY, 88.10).await;
    let refreshed = prices.fetch_all(FetchTrigger::Launch).await;
    let asked_for_nothing = matches!(
        refreshed,
        Err(FetchAllAssetPricesError::Failure(
            FetchPriceTask::NoFetchableHoldings
        ))
    );
    assert!(asked_for_nothing, "{refreshed:?}");

    assert_eq!(held.value().await, Some(881 * EURO));
}
