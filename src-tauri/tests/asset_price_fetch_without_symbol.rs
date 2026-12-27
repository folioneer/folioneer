//! #1201 — an asset whose provider symbol cannot be derived (MKT-110) is counted skipped and
//! listed among the assets the fetch could not price (MKT-114, MKT-171), never asked of the
//! provider; cash and an asset typed by hand stay out (MKT-116, MKT-151). Scenarios MKT-S5,
//! MKT-S6 and MKT-S7, through the public API on a real in-memory SQLite.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, PriceProvider, Quote, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::event_bus::{Event, UnpricedAsset};
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use std::sync::{Arc, Mutex};

/// A provider that serves 120.00 for any symbol and keeps every symbol it was asked for.
struct RecordingProvider {
    asked: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl PriceProvider for RecordingProvider {
    async fn fetch_price(&self, symbol: &str) -> anyhow::Result<Option<Quote>> {
        self.asked.lock().expect("lock").push(symbol.to_string());
        Ok(Some(Quote {
            price: 120_000_000,
            date: None,
        }))
    }
}

struct Ctx {
    accounts: Arc<AccountService>,
    assets: Arc<AssetService>,
    bus: Arc<SideEffectEventBus>,
    use_case: AssetPriceFetchUseCase,
    asked: Arc<Mutex<Vec<String>>>,
    account: String,
}

async fn ctx() -> Ctx {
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
    let accounts = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let assets = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let dispatcher = Arc::new(Dispatcher::new(
        Arc::new(RecordingProvider {
            asked: Arc::clone(&asked),
        }),
        Arc::new(SqliteAssetPriceRepository::new(pool.clone())),
        Arc::clone(&bus),
        Arc::new(|| jiff::ZonedDateTime::now().date()),
    ));
    let use_case = AssetPriceFetchUseCase::new(
        accounts.clone(),
        assets.clone(),
        Arc::new(FetchGuard::new()),
        dispatcher,
        Arc::new(CurrencyService::new(
            Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
            Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
        )),
    );
    let account = accounts
        .create(
            "Broker".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .expect("account")
        .id;
    Ctx {
        accounts,
        assets,
        bus,
        use_case,
        asked,
        account,
    }
}

impl Ctx {
    /// An asset of `reference`, held in the account.
    async fn hold(&self, name: &str, reference: &str) -> String {
        let asset = self
            .assets
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.to_string(),
                reference: reference.to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                risk_level: 3,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset");
        self.accounts
            .open_holding(
                &self.account,
                asset.id.clone(),
                EntryDate::on_the_day(day("2024-01-01")),
                folioneer_lib::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                1_000_000,
            )
            .await
            .expect("holding");
        asset.id
    }

    /// Starts `fetch` and waits for the task's outcome: (ok, skipped, unpriced).
    async fn outcome<F: std::future::Future>(&self, fetch: F) -> (u32, u32, Vec<UnpricedAsset>) {
        let mut rx = self.bus.subscribe();
        fetch.await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if let Event::AssetPriceFetchCompleted {
                    ok,
                    skipped,
                    unpriced,
                    ..
                } = rx.next().await.expect("bus open")
                {
                    return (ok, skipped, unpriced);
                }
            }
        })
        .await
        .expect("the fetch ends")
    }

    async fn price_of(&self, asset_id: &str) -> Option<i64> {
        self.assets
            .get_latest_price(asset_id)
            .await
            .expect("price read")
            .map(|price| price.price)
    }
}

fn ids(unpriced: &[UnpricedAsset]) -> Vec<String> {
    unpriced
        .iter()
        .map(|asset| asset.asset_id.clone())
        .collect()
}

// MKT-S5 — a fund Yahoo cannot be asked for: Ardent gets its price, the fund is listed among
// the prices not updated and keeps the one it had; Yahoo is never asked for it.
#[tokio::test]
async fn mkt_s5_a_fund_yahoo_cannot_be_asked_for_is_listed_unpriced() {
    let ctx = ctx().await;
    let ardent = ctx.hold("Ardent", "ARD").await;
    let fund = ctx.hold("Fund 2030", "FONDS_2030").await;
    ctx.assets
        .record_asset_price(&fund, day("2026-06-01"), 98.5)
        .await
        .expect("fund's price");

    let (ok, skipped, unpriced) = ctx
        .outcome(async {
            ctx.use_case
                .fetch_all(FetchTrigger::Manual)
                .await
                .expect("dispatched")
        })
        .await;

    assert_eq!(
        (ok, skipped),
        (1, 1),
        "Ardent priced, the fund skipped (MKT-119)"
    );
    assert_eq!(
        ids(&unpriced),
        vec![fund.clone()],
        "the fund is listed (MKT-171)"
    );
    assert_eq!(ctx.price_of(&ardent).await, Some(120_000_000));
    assert_eq!(
        ctx.price_of(&fund).await,
        Some(98_500_000),
        "the fund keeps its price"
    );
    let asked = ctx.asked.lock().expect("lock").clone();
    assert_eq!(
        asked,
        vec!["ARD".to_string()],
        "Yahoo is asked for Ardent only"
    );
}

// MKT-S6 — nothing but a flat and some cash: the launch fetch is not refused (MKT-111); the
// flat is listed, the cash is not (MKT-116).
#[tokio::test]
async fn mkt_s6_a_flat_and_cash_alone_list_the_flat() {
    let ctx = ctx().await;
    CashUseCase::new(ctx.accounts.clone(), ctx.assets.clone())
        .record_deposit(
            &ctx.account,
            EntryDate::on_the_day(day("2024-01-02")),
            5_000_000_000,
            None,
        )
        .await
        .expect("cash");
    let flat = ctx.hold("Flat", "APPART LYON").await;

    let (ok, skipped, unpriced) = ctx
        .outcome(async {
            ctx.use_case
                .fetch_all(FetchTrigger::Launch)
                .await
                .expect("not refused (MKT-111)")
        })
        .await;

    assert_eq!((ok, skipped), (0, 1));
    assert_eq!(ids(&unpriced), vec![flat], "only the flat is listed");
    let asked = ctx.asked.lock().expect("lock").clone();
    assert!(asked.is_empty(), "Yahoo is asked for nothing");
}

// MKT-S7 — the fund is no longer listed once its price is typed by hand (MKT-151), and its
// price is still the one typed.
#[tokio::test]
async fn mkt_s7_a_fund_typed_by_hand_is_not_listed() {
    let ctx = ctx().await;
    ctx.hold("Ardent", "ARD").await;
    let fund = ctx.hold("Fund 2030", "FONDS_2030").await;
    ctx.assets
        .record_asset_price(&fund, day("2026-06-01"), 104.2)
        .await
        .expect("typed price");
    ctx.assets
        .block_price_refresh(&fund)
        .await
        .expect("typed by hand");

    let (_, skipped, unpriced) = ctx
        .outcome(async {
            ctx.use_case
                .fetch_all(FetchTrigger::Manual)
                .await
                .expect("dispatched")
        })
        .await;

    assert_eq!(skipped, 0);
    assert!(unpriced.is_empty(), "the fund is not listed");
    assert_eq!(ctx.price_of(&fund).await, Some(104_200_000));
}
