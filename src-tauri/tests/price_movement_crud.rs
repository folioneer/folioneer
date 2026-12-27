//! Integration tests for the Price Movement report (PMV spec) — the wiring
//! between `fetch_all_asset_prices`'s `trigger` argument and the
//! `AssetPriceFetchCompleted.movement` payload (PMV-010/011/015).
//!
//! Exercises the full stack through the public API: orchestrator constructor →
//! AccountService / AssetService → real in-memory SQLite, mirroring
//! `asset_price_fetch_crud.rs`. No mocks — per test-rules.md Tier 3.

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use folioneer_lib::context::asset::AssetPriceRepository;
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::event_bus::PriceMovementReport;
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    movement_capture::PriceMovementCapture, AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use portfolio::Portfolio;
use std::collections::HashSet;
use std::sync::Arc;

async fn make_pool() -> sqlx::Pool<sqlx::Sqlite> {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    pool
}

/// PMV-026 — stands in for a writer that is not this refresh: a concurrent
/// Scheduled fetch (SPF-023) or a manual entry. It writes a newer price straight to the database
/// during the fetch loop — i.e. squarely inside the capture -> report window —
/// and then reports no quote of its own, so nothing enters `fetched`.
struct ThirdPartyWritingProvider {
    pool: sqlx::SqlitePool,
    asset_id: String,
}

#[async_trait::async_trait]
impl folioneer_lib::context::asset::PriceProvider for ThirdPartyWritingProvider {
    async fn fetch_price(
        &self,
        _symbol: &str,
    ) -> anyhow::Result<Option<folioneer_lib::context::asset::Quote>> {
        let repo = SqliteAssetPriceRepository::new(self.pool.clone());
        repo.upsert(folioneer_lib::context::asset::AssetPrice::restore(
            self.asset_id.clone(),
            day("2026-09-12"),
            999_000_000,
            folioneer_lib::context::asset::AssetPriceSource::Manual,
        ))
        .await
        .expect("third-party write");
        Ok(None)
    }
}

struct OkProvider;
#[async_trait::async_trait]
impl folioneer_lib::context::asset::PriceProvider for OkProvider {
    async fn fetch_price(
        &self,
        _symbol: &str,
    ) -> anyhow::Result<Option<folioneer_lib::context::asset::Quote>> {
        Ok(Some(folioneer_lib::context::asset::Quote {
            price: 120_000_000,
            date: Some(day("2026-09-11")),
        }))
    }
}

struct Ctx {
    use_case: AssetPriceFetchUseCase,
    bus: Arc<SideEffectEventBus>,
    account_id: String,
    asset_id: String,
}

async fn build_ctx() -> Ctx {
    build_ctx_with_provider(make_pool().await, |_| Arc::new(OkProvider)).await
}

/// Same fixture, with the price provider chosen by the caller. The factory
/// receives the seeded asset id so a provider can act on that asset.
async fn build_ctx_with_provider<F>(pool: sqlx::SqlitePool, provider: F) -> Ctx
where
    F: FnOnce(String) -> Arc<dyn folioneer_lib::context::asset::PriceProvider>,
{
    let bus = Arc::new(SideEffectEventBus::new());

    let account_service = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let asset_service = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));

    let asset = asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Apple".to_string(),
            reference: "AAPL".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 4,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("seed asset");
    // A baseline price recorded before the refresh, so the "before" reading is non-zero.
    asset_service
        .record_asset_price(&asset.id, day("2026-09-01"), 100.0)
        .await
        .expect("seed baseline price");

    let account = account_service
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("seed account");
    account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-01-01")),
            folioneer_lib::shared::domain::quantity::from_surface(1_000_000),
            100_000_000,
            1_000_000,
        )
        .await
        .expect("seed holding");

    let currency_service = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    let dispatcher = Arc::new(Dispatcher::new(
        provider(asset.id.clone()),
        Arc::new(SqliteAssetPriceRepository::new(pool.clone())),
        Arc::clone(&bus),
        Arc::new(|| jiff::ZonedDateTime::now().date()),
    ));
    let use_case = AssetPriceFetchUseCase::new(
        account_service,
        asset_service,
        Arc::new(FetchGuard::new()),
        dispatcher,
        currency_service,
    );

    Ctx {
        use_case,
        bus,
        account_id: account.id,
        asset_id: asset.id,
    }
}

async fn await_completion(bus: &SideEffectEventBus) -> Event {
    let mut rx = bus.subscribe();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let event = rx
                .next()
                .await
                .expect("bus closed before AssetPriceFetchCompleted arrived");
            if matches!(event, Event::AssetPriceFetchCompleted { .. }) {
                return event;
            }
        }
    })
    .await
    .expect("AssetPriceFetchCompleted within timeout")
}

/// PMV-010/011 — a Global refresh (`trigger == Manual`) publishes
/// `AssetPriceFetchCompleted` carrying a present Price Movement report.
/// Exercises the full call chain: command surface → orchestrator → dispatcher
/// → event bus.
#[tokio::test]
async fn fetch_all_with_manual_trigger_publishes_a_price_movement_report() {
    let ctx = build_ctx().await;

    ctx.use_case
        .fetch_all(FetchTrigger::Manual)
        .await
        .expect("dispatch");

    let event = await_completion(&ctx.bus).await;
    let Event::AssetPriceFetchCompleted { movement, .. } = event else {
        panic!("expected AssetPriceFetchCompleted");
    };

    assert!(
        movement.is_some(),
        "a Manual-trigger Global refresh must carry a Price Movement report (PMV-010/011)"
    );
    let report = movement.unwrap();
    assert_eq!(
        report.rows.len(),
        1,
        "one row for the single seeded account"
    );

    // PMV-021/022/024 — the seed is fully determined: 1 unit held, a baseline
    // price of 100.00 recorded on 2026-09-01, and a provider quote of 120.00
    // dated 2026-09-11. Asserting only `is_some()` would let the whole capture
    // and overlay pipeline return anything at all.
    let row = &report.rows[0];
    assert_eq!(
        row.before, 100_000_000,
        "PMV-021 — the reading taken before the fetch"
    );
    assert_eq!(
        row.after, 120_000_000,
        "PMV-022 — the reading over this refresh's own write"
    );
    assert_eq!(
        row.movement_pct,
        Some(20_000_000),
        "PMV-024 — +20.00% in micro-percent"
    );
    assert!(
        !row.incomplete,
        "PMV-032 — the holding was priced, so nothing is incomplete"
    );
    assert_eq!(
        row.account_id, ctx.account_id,
        "the row describes the seeded account"
    );

    // PMV-050 — both observation dates come from the capture, not the panel.
    assert_eq!(
        report.observed_from.as_deref(),
        Some("2026-09-01"),
        "PMV-050 — the date the portfolio carried before this refresh"
    );
    assert_eq!(
        report.observed_to.as_deref(),
        Some("2026-09-11"),
        "PMV-050 — the date this refresh produced"
    );

    // PMV-040/041 — the total is converted and derived from the totals.
    assert_eq!(report.total_currency, "EUR");
    assert_eq!(report.total_before, 100_000_000);
    assert_eq!(report.total_after, 120_000_000);
    assert_eq!(report.total_movement_pct, Some(20_000_000));
    assert!(!report.incomplete, "PMV-043");
}

/// PMV-010/015 — the launch auto-fetch (`trigger == Launch`) never reports
/// movement, even though it runs the exact same scope (MKT-130).
#[tokio::test]
async fn fetch_all_with_launch_trigger_publishes_no_price_movement_report() {
    let ctx = build_ctx().await;

    ctx.use_case
        .fetch_all(FetchTrigger::Launch)
        .await
        .expect("dispatch");

    let event = await_completion(&ctx.bus).await;
    let Event::AssetPriceFetchCompleted { movement, .. } = event else {
        panic!("expected AssetPriceFetchCompleted");
    };

    assert!(
        movement.is_none(),
        "the launch auto-fetch must never carry a Price Movement report"
    );
}

/// PMV-010 — an Account refresh never reports movement, whatever its outcome.
/// It shares the dispatcher with the Global refresh, so this is the limb that
/// would silently start reporting if the trigger ever stopped gating it. Also
/// shows it absent on an account-scoped fetch.
#[tokio::test]
async fn fetch_for_account_publishes_no_price_movement_report() {
    let ctx = build_ctx().await;

    ctx.use_case
        .fetch_for_account(&ctx.account_id)
        .await
        .expect("dispatch");

    let event = await_completion(&ctx.bus).await;
    let Event::AssetPriceFetchCompleted { movement, .. } = event else {
        panic!("expected AssetPriceFetchCompleted");
    };

    assert!(
        movement.is_none(),
        "an Account refresh must never carry a Price Movement report (PMV-010)"
    );
}

/// PMV-026 — a price written during the refresh by anything other than this
/// refresh is excluded from the later reading. The provider writes 999.00 dated
/// 2026-09-12 directly to the database inside the fetch loop and then returns no
/// quote, so `fetched` stays empty. A report built by re-reading the database
/// would value the holding at 999.00; one built from this refresh's own writes
/// keeps the 100.00 baseline. That difference is what this test discriminates —
/// a `build_report` unit test cannot, because the foreign write is not
/// expressible in its inputs.
#[tokio::test]
async fn a_price_written_by_another_writer_during_the_refresh_is_excluded() {
    let pool = make_pool().await;
    let ctx = build_ctx_with_provider(pool.clone(), |asset_id| {
        Arc::new(ThirdPartyWritingProvider {
            pool: pool.clone(),
            asset_id,
        })
    })
    .await;

    ctx.use_case
        .fetch_all(FetchTrigger::Manual)
        .await
        .expect("dispatch");

    let event = await_completion(&ctx.bus).await;
    let Event::AssetPriceFetchCompleted { movement, .. } = event else {
        panic!("expected AssetPriceFetchCompleted");
    };
    let report = movement.expect("a Manual refresh reports movement");
    let row = &report.rows[0];

    // Guard against a vacuous pass: if the foreign write never landed there
    // would be nothing for a re-reading implementation to pick up, and this
    // test would prove nothing at all.
    let latest = SqliteAssetPriceRepository::new(pool.clone())
        .get_latest(&ctx.asset_id)
        .await
        .expect("latest price")
        .expect("the third party wrote a price");
    assert_eq!(
        latest.price, 999_000_000,
        "the foreign write must actually be in the database for this test to mean anything"
    );

    assert_eq!(
        row.after, 100_000_000,
        "PMV-026 — the later reading must ignore a write this refresh did not make \
         (a re-reading implementation would report 999_000_000 here)"
    );
    assert_eq!(
        row.movement_pct, None,
        "the account is unmoved by this refresh"
    );
    assert_eq!(
        report.observed_to, None,
        "nor may a foreign write raise the observed-to date this refresh reports"
    );
}

/// Every held asset refreshed by hand, each quoted at 120.00: the report, if there is one.
async fn refreshed(p: &Portfolio, bus: &Arc<SideEffectEventBus>) -> Option<PriceMovementReport> {
    let today = jiff::civil::date(2026, 9, 11);
    AssetPriceFetchUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
        Arc::new(FetchGuard::new()),
        Arc::new(Dispatcher::new(
            Arc::new(OkProvider),
            Arc::new(SqliteAssetPriceRepository::new(p.pool.clone())),
            Arc::clone(bus),
            Arc::new(move || today),
        )),
        Arc::clone(&p.services.currency_service),
    )
    .fetch_all(FetchTrigger::Manual)
    .await
    .expect("dispatch");
    match await_completion(bus).await {
        Event::AssetPriceFetchCompleted { movement, .. } => movement,
        other => panic!("expected AssetPriceFetchCompleted, got {other:?}"),
    }
}

/// PMV-050 — the date the portfolio carried before the refresh is the most recent observation
/// among the holdings the fetch attempts: neither the oldest, nor the first met, nor the date
/// of a holding left out of the fetch.
#[tokio::test]
async fn pmv_050_the_earlier_date_is_the_most_recent_among_the_holdings_in_scope() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    for (reference, last_price) in [
        ("AAA", "2026-09-08"),
        ("BBB", "2026-09-10"),
        ("CCC", "2026-09-09"),
        ("LOCKED", "2026-09-11"),
    ] {
        let stock = p.stock(reference, "EUR").await;
        p.opened(&account, &stock, "2024-01-02", 1, 100).await;
        p.priced(&stock, last_price, 100.0).await;
        if reference == "LOCKED" {
            let assets = &p.services.asset_service;
            assets.block_price_refresh(&stock).await.expect("locked");
        }
    }
    let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
    let report = report.expect("a report");
    assert_eq!(report.observed_from.as_deref(), Some("2026-09-10"));
}

/// PMV-S1 — an account whose price the owner types is not in the report when it did not move;
/// the total counts it, and the report says one account was left out.
#[tokio::test]
async fn pmv_s1_an_account_that_did_not_move_is_counted_and_not_listed() {
    let p = Portfolio::new().await;
    let savings = p.account("Savings plan", "EUR").await;
    let fund = p.stock("FUND", "EUR").await;
    p.opened(&savings, &fund, "2024-01-02", 50, 5_000).await;
    p.priced(&fund, "2026-01-05", 100.0).await;
    let assets = &p.services.asset_service;
    assets.block_price_refresh(&fund).await.expect("locked");
    let broker = p.account("Broker", "EUR").await;
    let stock = p.stock("ACM", "EUR").await;
    p.opened(&broker, &stock, "2024-01-02", 5, 500).await;
    p.priced(&stock, "2026-09-10", 100.0).await;

    let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
    let report = report.expect("a report");

    let listed: Vec<&str> = report.rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(listed, ["Broker"]);
    assert_eq!(report.unchanged_accounts, 1);
    assert_eq!(report.total_before, 5_500_000_000);
    assert_eq!(report.total_after, 5_600_000_000);
}

/// PMV-S3 — an account in dollars whose shares kept their price is not in the report: the
/// dollar's rise is no change of price (PMV-020).
#[tokio::test]
async fn pmv_s3_an_account_only_the_dollar_moved_is_not_listed() {
    let p = Portfolio::new().await;
    let broker = p.account("Broker US", "USD").await;
    let stock = p.stock("ACM", "USD").await;
    p.opened(&broker, &stock, "2024-01-02", 1, 100).await;
    p.priced(&stock, "2026-09-10", 120.0).await;
    let currencies = &p.services.currency_service;
    for (date, rate) in [("2026-09-10", 900_000), ("2026-09-11", 950_000)] {
        currencies
            .record_currency_rate("USD".into(), "EUR".into(), day(date), rate)
            .await
            .expect("rate");
    }

    let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
    let report = report.expect("a report");

    assert!(report.rows.is_empty());
    assert_eq!(report.unchanged_accounts, 1);
    // PMV-050 — the dates are read of its holdings too, though it has no entry.
    assert_eq!(report.observed_from.as_deref(), Some("2026-09-10"));
    assert_eq!(report.observed_to.as_deref(), Some("2026-09-11"));
}

/// FXR-S1 — FXR-038, PMV-021: a holding's first price is converted at its purchase's rate, and
/// its cost is not shown as lost. FXR-039: that rate never brings the account in dollars into
/// the total.
#[tokio::test]
async fn fxr_s1_a_first_price_is_converted_at_the_purchase_rate() {
    let p = Portfolio::new().await;
    let stock = p.stock("ARDENT", "USD").await;
    let dollars = p.account("In dollars", "USD").await;
    p.opened(&dollars, &stock, "2024-01-02", 1, 100).await;
    let broker = p.account("Broker", "EUR").await;
    CashUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
    .record_deposit(
        &broker,
        EntryDate::on_the_day(day("2026-09-01")),
        900_000_000,
        None,
    )
    .await
    .expect("deposit");
    p.trade()
        .buy_holding(
            &broker,
            TradeFigures {
                asset_id: stock.clone(),
                date: EntryDate::on_the_day(day("2026-09-01")),
                quantity: from_surface(10_000_000),
                unit_price: 100_000_000,
                exchange_rate: Some(900_000),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("purchase");

    let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
    let report = report.expect("a report");

    let row = report.rows.iter().find(|row| row.name == "Broker");
    let row = row.expect("Broker's row");
    assert_eq!((row.before, row.after), (900_000_000, 1_080_000_000));
    assert!(!row.incomplete);
    assert_eq!(report.total_after, 1_080_000_000);
    assert!(report.incomplete, "the account in dollars has no rate");
}

/// PMV-032 — an account that cannot be converted, or that holds what cannot be, is listed as
/// incomplete though it did not move.
#[tokio::test]
async fn pmv_032_an_account_without_a_usable_rate_is_listed_as_incomplete() {
    for (account_currency, asset_currency) in [("USD", "USD"), ("EUR", "USD")] {
        let p = Portfolio::new().await;
        let account = p.account("Broker", account_currency).await;
        let stock = p.stock("ACM", asset_currency).await;
        p.opened(&account, &stock, "2024-01-02", 1, 100).await;
        p.priced(&stock, "2026-09-10", 120.0).await;

        let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
        let report = report.expect("a report");

        let case = format!("{account_currency}/{asset_currency}");
        assert_eq!(report.rows.len(), 1, "{case}");
        let row = &report.rows[0];
        assert!(row.incomplete, "{case}");
        assert_eq!(row.before, row.after, "{case}");
        assert!(report.incomplete, "{case}");
    }
}

/// PMV-014 — a rate that cannot be read, of an account to the reference currency or of a holding
/// to its account's, gives no report; the refresh still records its prices.
#[tokio::test]
async fn pmv_014_a_failed_rate_reading_gives_no_report_and_the_prices_are_kept() {
    for (account_currency, asset_currency) in [("USD", "USD"), ("EUR", "USD")] {
        let p = Portfolio::new().await;
        let account = p.account("Broker", account_currency).await;
        let stock = p.stock("AAPL", asset_currency).await;
        p.opened(&account, &stock, "2024-01-02", 1, 100).await;
        p.damaged("currency_rates").await;
        let report = refreshed(&p, &Arc::new(SideEffectEventBus::new())).await;
        assert!(report.is_none(), "{account_currency}/{asset_currency}");
        assert_eq!(p.price_days(&stock).await, ["2026-09-11"]);
    }
}

/// PMV-014 — a portfolio that stops being readable once the refresh has started gives no report
/// rather than one of a part of it: its reference currency, its accounts, their holdings, the
/// assets held, their prices.
#[tokio::test]
async fn pmv_014_an_unreadable_portfolio_gives_no_report() {
    let today = jiff::civil::date(2026, 9, 11);
    for table in [
        "portfolio_settings",
        "accounts",
        "holdings",
        "assets",
        "asset_prices",
    ] {
        let p = Portfolio::new().await;
        let account = p.account("Broker", "EUR").await;
        let stock = p.stock("ACM", "EUR").await;
        p.opened(&account, &stock, "2024-01-02", 1, 100).await;
        let capture = PriceMovementCapture::new(
            Arc::clone(&p.services.account_service),
            Arc::clone(&p.services.asset_service) as _,
            Arc::clone(&p.services.currency_service),
        );
        let scope = HashSet::from([stock]);
        assert!(capture.capture(&scope, today).await.is_some());
        p.damaged(table).await;
        assert!(capture.capture(&scope, today).await.is_none(), "{table}");
    }
}
