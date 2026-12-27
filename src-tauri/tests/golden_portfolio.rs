//! Golden portfolio — the figures a fixed synthetic portfolio must produce.
//!
//! A two-account, two-currency portfolio is built through the real services
//! against a fresh in-memory database, then every figure the user reads is
//! computed and compared to `tests/golden/expected.json`: the as-of holdings
//! view of each account, the yearly and monthly performance series, the global
//! performance series in the reference currency, the accounts list, and the
//! price-movement report of a refresh. Any drift fails.
//!
//! The snapshot is pinned to dates in the past and to a fixed "today" for the
//! refresh, so it does not move with the calendar. Generated identifiers and
//! the one calendar-relative figure (year-to-date on the accounts list) are
//! stripped before comparison. The accounts list converts foreign holdings at
//! the rate in force on the real today; the fixture's newest rate is dated
//! 2025-07-01, so every later day resolves the same rate. Array order is
//! pinned: it is what the user sees.
//!
//! A moved number is a failing build until the change that moves it names the
//! figure in its entry's Done when and regenerates the file:
//!
//!     GOLDEN_UPDATE=1 cargo test --test golden_portfolio
#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TradeOp;
use folioneer_lib::context::account::{PaidIn, PaymentTerms};
use std::sync::Arc;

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
use folioneer_lib::context::fee_schedule::FeeFrequency;
use folioneer_lib::core::event_bus::Event;
use folioneer_lib::core::{Database, PortfolioStore, SideEffectEventBus};
use folioneer_lib::use_cases::files::backup::{BackupUseCase, RestoreSource};
use folioneer_lib::use_cases::market_data::asset_price_fetch::dispatcher::Dispatcher;
use folioneer_lib::use_cases::market_data::asset_price_fetch::{
    AssetPriceFetchUseCase, FetchGuard, FetchTrigger,
};
use folioneer_lib::use_cases::performance::account_performance::AccountPerformanceUseCase;
use folioneer_lib::use_cases::performance::global_performance::GlobalPerformanceUseCase;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::shared::agents_connected::{AgentsConnected, AgentsKeptOut};
use folioneer_lib::use_cases::transaction::fee_generation::FeeGenerationOrchestrator;
use folioneer_lib::use_cases::transaction::fee_schedule::FeeScheduleUseCase;
use serde_json::{Map, Value};

const EXPECTED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/expected.json");
const AS_OF: &str = "2025-12-31";
const REFRESH_DAY: &str = "2026-01-05";
const LAST_PINNED_YEAR: i64 = 2025;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn price(v: f64) -> i64 {
    (v * 1_000_000.0).round() as i64
}

/// Quotes for the refresh, keyed by asset reference, all dated `REFRESH_DAY`.
struct FixedQuotes;

#[async_trait::async_trait]
impl PriceProvider for FixedQuotes {
    async fn fetch_price(&self, symbol: &str) -> anyhow::Result<Option<Quote>> {
        let quoted = match symbol {
            "ALPHA" => 140.0,
            "BETA" => 128.0,
            "GAMMA" => 215.0,
            _ => return Ok(None),
        };
        Ok(Some(Quote {
            price: price(quoted),
            date: Some(day(REFRESH_DAY)),
        }))
    }
}

struct Portfolio {
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    currency_service: Arc<CurrencyService>,
    bus: Arc<SideEffectEventBus>,
    pool: sqlx::SqlitePool,
    main_eur: String,
    growth_usd: String,
}

async fn make_pool() -> sqlx::SqlitePool {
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

fn month_end(month_index: u32) -> String {
    // month_index 1..=24 walks 2024-01 .. 2025-12; every month ends on its last day.
    let year = 2024 + (month_index - 1) / 12;
    let month = (month_index - 1) % 12 + 1;
    let last_day = match month {
        2 if year.is_multiple_of(4) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    format!("{year}-{month:02}-{last_day:02}")
}

/// Builds the portfolio. Every figure downstream derives from what happens here;
/// change it only together with `expected.json` and the entry that asks for it.
async fn build_portfolio() -> Portfolio {
    build_portfolio_on(make_pool().await).await
}

/// The services over the portfolio in `pool`, whose two accounts are given by ID.
fn open_portfolio(pool: sqlx::SqlitePool, main_eur: String, growth_usd: String) -> Portfolio {
    let bus = Arc::new(SideEffectEventBus::new());
    let account_service = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let asset_service = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));
    let currency_service = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    Portfolio {
        account_service,
        asset_service,
        currency_service,
        bus,
        pool,
        main_eur,
        growth_usd,
    }
}

async fn build_portfolio_on(pool: sqlx::SqlitePool) -> Portfolio {
    let opened = open_portfolio(pool.clone(), String::new(), String::new());
    let (account_service, asset_service, currency_service) = (
        &opened.account_service,
        &opened.asset_service,
        &opened.currency_service,
    );

    asset_service
        .seed_cash_asset("EUR")
        .await
        .expect("EUR cash");
    asset_service
        .seed_cash_asset("USD")
        .await
        .expect("USD cash");

    // Exchange rates: four observations, so conversions pick different rates over time.
    currency_service
        .declare_currency_pair("USD".into(), "EUR".into())
        .await
        .expect("pair");
    for (date, rate) in [
        ("2024-01-01", 0.90),
        ("2024-07-01", 0.92),
        ("2025-01-01", 0.95),
        ("2025-07-01", 0.93),
    ] {
        currency_service
            .record_currency_rate("USD".into(), "EUR".into(), day(date), price(rate))
            .await
            .expect("rate");
    }

    // Three assets: two in EUR, one in USD; Gamma's price series has gaps.
    let mut ids = Vec::with_capacity(3);
    for (name, reference, currency, class) in [
        ("Alpha Industries", "ALPHA", "EUR", AssetClass::Stocks),
        ("Beta Corp", "BETA", "USD", AssetClass::Stocks),
        ("Gamma Fund", "GAMMA", "EUR", AssetClass::Stocks),
    ] {
        let asset = asset_service
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.into(),
                reference: reference.into(),
                isin: None,
                class,
                currency: currency.into(),
                risk_level: 3,
                category_id: SYSTEM_CATEGORY_ID.into(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .expect("asset");
        ids.push(asset.id);
    }
    let (alpha, beta, gamma) = (ids[0].clone(), ids[1].clone(), ids[2].clone());

    for month in 1..=24u32 {
        let date = month_end(month);
        let m = f64::from(month);
        asset_service
            .record_asset_price(&alpha, day(&date), 100.0 + m * 1.5)
            .await
            .expect("alpha price");
        asset_service
            .record_asset_price(&beta, day(&date), 150.0 - m * 0.5)
            .await
            .expect("beta price");
        if !month.is_multiple_of(7) {
            asset_service
                .record_asset_price(&gamma, day(&date), 200.0 + f64::from(month % 5) * 3.0)
                .await
                .expect("gamma price");
        }
    }

    // Main EUR: buys (one in USD), a dividend, free shares, a split, a partial sale, a one-off fee.
    let main_eur = account_service
        .create("Main EUR".into(), "Bank One".into(), "EUR".into(), true)
        .await
        .expect("main account")
        .id;
    account_service
        .record_deposit(
            &main_eur,
            EntryDate::on_the_day(day("2024-01-02")),
            micro(20_000),
            None,
        )
        .await
        .expect("deposit");
    account_service
        .buy_holding(
            &main_eur,
            TradeOp {
                asset_id: alpha.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(50)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: micro(5),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy alpha");
    account_service
        .buy_holding(
            &main_eur,
            TradeOp {
                asset_id: gamma.clone(),
                date: EntryDate::on_the_day(day("2024-02-10")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(8)),
                unit_price: micro(200),
                exchange_rate: micro(1),
                fees: micro(4),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy gamma");
    // A USD holding in the EUR account: the per-holding conversion path.
    account_service
        .buy_holding(
            &main_eur,
            TradeOp {
                asset_id: beta.clone(),
                date: EntryDate::on_the_day(day("2024-04-08")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(140),
                exchange_rate: price(0.90),
                fees: micro(1),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy beta in eur account");
    account_service
        .record_dividend(
            &main_eur,
            alpha.clone(),
            PaymentTerms::new(
                EntryDate::on_the_day(day("2024-06-14")),
                price(75.5),
                PaidIn::new("EUR", micro(1)),
                None,
            ),
        )
        .await
        .expect("dividend");
    account_service
        .record_free_shares(
            &main_eur,
            alpha.clone(),
            EntryDate::on_the_day(day("2024-09-02")),
            folioneer_lib::shared::domain::quantity::from_surface(micro(5)),
            None,
        )
        .await
        .expect("free shares");
    account_service
        .record_split(
            &main_eur,
            gamma.clone(),
            EntryDate::on_the_day(day("2025-02-03")),
            micro(2),
            None,
        )
        .await
        .expect("split");
    account_service
        .sell_holding(
            &main_eur,
            TradeOp {
                asset_id: alpha.clone(),
                date: EntryDate::on_the_day(day("2025-03-11")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(120),
                exchange_rate: micro(1),
                fees: micro(3),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sell alpha");
    account_service
        .record_management_fee(
            &main_eur,
            alpha.clone(),
            EntryDate::on_the_day(day("2025-06-30")),
            micro(1),
            None,
        )
        .await
        .expect("one-off fee");

    // Growth USD: one holding, a recurring fee schedule that ends in the past, a sale.
    let growth_usd = account_service
        .create("Growth USD".into(), "Bank Two".into(), "USD".into(), true)
        .await
        .expect("growth account")
        .id;
    account_service
        .record_deposit(
            &growth_usd,
            EntryDate::on_the_day(day("2024-03-01")),
            micro(8_000),
            None,
        )
        .await
        .expect("deposit usd");
    account_service
        .buy_holding(
            &growth_usd,
            TradeOp {
                asset_id: beta.clone(),
                date: EntryDate::on_the_day(day("2024-03-05")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(20)),
                unit_price: micro(140),
                exchange_rate: micro(1),
                fees: micro(2),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("buy beta");
    let services = folioneer_lib::shared::infrastructure::container::AppContainer::build(
        pool.clone(),
        None,
        None,
        None,
    );
    FeeScheduleUseCase::new(account_service.clone(), Arc::clone(&services.fee_schedules))
        .create_fee_schedule(
            &growth_usd,
            beta.clone(),
            price(1.2),
            FeeFrequency::Monthly,
            day("2024-06-01"),
            Some(day("2024-12-31")),
        )
        .await
        .expect("fee schedule");
    FeeGenerationOrchestrator::new(
        account_service.clone(),
        services.fee_schedules,
        services.transactions,
    )
    .apply_due_fee_deductions()
    .await
    .expect("fee catch-up");
    account_service
        .sell_holding(
            &growth_usd,
            TradeOp {
                asset_id: beta.clone(),
                date: EntryDate::on_the_day(day("2025-08-20")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(5)),
                unit_price: micro(130),
                exchange_rate: micro(1),
                fees: micro(0),
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("sell beta");

    Portfolio {
        main_eur,
        growth_usd,
        ..opened
    }
}

async fn refresh_report(p: &Portfolio) -> Value {
    let dispatcher = Arc::new(Dispatcher::new(
        Arc::new(FixedQuotes),
        Arc::new(SqliteAssetPriceRepository::new(p.pool.clone())),
        Arc::clone(&p.bus),
        Arc::new(|| day(REFRESH_DAY)),
    ));
    let use_case = AssetPriceFetchUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        Arc::new(FetchGuard::new()),
        dispatcher,
        p.currency_service.clone(),
    );
    let mut rx = p.bus.subscribe();
    use_case
        .fetch_all(FetchTrigger::Manual)
        .await
        .expect("refresh");
    let event = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let event = rx.next().await.expect("bus closed");
            if matches!(event, Event::AssetPriceFetchCompleted { .. }) {
                return event;
            }
        }
    })
    .await
    .expect("refresh completed");
    let Event::AssetPriceFetchCompleted { movement, .. } = event else {
        panic!("expected AssetPriceFetchCompleted");
    };
    serde_json::to_value(movement.expect("a manual refresh carries a report")).expect("json")
}

/// Removes generated ids and calendar-relative fields and drops periods after
/// the last pinned year. Array order is kept: the order the services return is
/// part of what the user sees, so it is pinned like any other figure.
fn canonical(value: Value) -> Value {
    const DROPPED_KEYS: &[&str] = &["id", "asset_id", "account_id", "ytd_performance_pct"];
    match value {
        Value::Object(map) => {
            let kept: Map<String, Value> = map
                .into_iter()
                .filter(|(k, _)| !DROPPED_KEYS.contains(&k.as_str()))
                .map(|(k, v)| (k, canonical(v)))
                .collect();
            Value::Object(kept)
        }
        Value::Array(items) => {
            let kept: Vec<Value> = items
                .into_iter()
                .filter(|item| {
                    item.get("year")
                        .and_then(Value::as_i64)
                        .is_none_or(|year| year <= LAST_PINNED_YEAR)
                })
                .map(canonical)
                .collect();
            Value::Array(kept)
        }
        other => other,
    }
}

fn differences(path: &str, expected: &Value, actual: &Value, out: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            for key in e.keys().chain(a.keys().filter(|k| !e.contains_key(*k))) {
                let child = format!("{path}.{key}");
                match (e.get(key), a.get(key)) {
                    (Some(ev), Some(av)) => differences(&child, ev, av, out),
                    (Some(_), None) => out.push(format!("{child}: missing in actual")),
                    (None, Some(_)) => out.push(format!("{child}: new in actual")),
                    (None, None) => {}
                }
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            for (index, (ev, av)) in e.iter().zip(a).enumerate() {
                differences(&format!("{path}[{index}]"), ev, av, out);
            }
            for (index, item) in e.iter().enumerate().skip(a.len()) {
                out.push(format!("{path}[{index}]: missing in actual: {item}"));
            }
            for (index, item) in a.iter().enumerate().skip(e.len()) {
                out.push(format!("{path}[{index}]: new in actual: {item}"));
            }
        }
        _ if expected != actual => {
            out.push(format!("{path}: expected {expected}, actual {actual}"))
        }
        _ => {}
    }
}

/// Every pinned figure of `p`.
async fn figures(p: &Portfolio) -> Value {
    let details = AccountDetailsUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let performance = AccountPerformanceUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let global = GlobalPerformanceUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let summaries = AccountSummaryUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );

    let mut actual = Map::new();
    for (label, id) in [("main_eur", &p.main_eur), ("growth_usd", &p.growth_usd)] {
        let view = details
            .get_account_details(id, Some(day(AS_OF)))
            .await
            .expect("details");
        actual.insert(
            format!("details_{label}_as_of_{AS_OF}"),
            serde_json::to_value(view).expect("json"),
        );
        let series = performance
            .get_account_performance(id, None)
            .await
            .expect("performance");
        actual.insert(
            format!("performance_{label}"),
            serde_json::to_value(series).expect("json"),
        );
    }
    let global_series = global
        .get_global_performance(None, None)
        .await
        .expect("global");
    actual.insert(
        "global_performance".into(),
        serde_json::to_value(global_series).expect("json"),
    );
    let list = summaries.get_account_summaries().await.expect("summaries");
    actual.insert(
        "account_summaries".into(),
        serde_json::to_value(list).expect("json"),
    );
    actual.insert(
        format!("price_movement_{REFRESH_DAY}"),
        refresh_report(p).await,
    );
    canonical(Value::Object(actual))
}

#[tokio::test]
async fn golden_portfolio_figures_are_unchanged() {
    let actual = figures(&build_portfolio().await).await;
    let rendered = serde_json::to_string_pretty(&actual).expect("render") + "\n";

    if std::env::var_os("GOLDEN_UPDATE").is_some() {
        std::fs::write(EXPECTED, &rendered).expect("write expected.json");
        return;
    }
    assert_golden(&actual);
}

/// No AI agent is connected.
struct NoAgent;
impl AgentsKeptOut for NoAgent {}

#[async_trait::async_trait]
impl AgentsConnected for NoAgent {
    fn names(&self) -> Vec<String> {
        Vec::new()
    }
    async fn end_sessions(&self) {}

    async fn disconnect(&self) -> Box<dyn AgentsKeptOut> {
        Box::new(NoAgent)
    }
}

/// An empty portfolio of its own in `folder`, with what saves and restores it.
async fn computer(folder: &std::path::Path) -> (sqlx::SqlitePool, BackupUseCase) {
    let pool = Database::new(folder.to_path_buf())
        .await
        .expect("portfolio")
        .pool;
    let backup = BackupUseCase::new(
        Arc::new(PortfolioStore::new(
            pool.clone(),
            folder.to_path_buf(),
            "0.29.0",
        )),
        Arc::new(NoAgent),
        Arc::new(SideEffectEventBus::new()),
    );
    (pool, backup)
}

// BAK-S7, BAK-010 — saved on one computer and restored on another, the portfolio gives every
// figure it gave: the golden ones.
#[tokio::test]
async fn bak_s7_a_restored_portfolio_gives_the_golden_figures() {
    let folders: [tempfile::TempDir; 3] =
        std::array::from_fn(|_| tempfile::tempdir().expect("folder"));
    let (pool, saving) = computer(folders[0].path()).await;
    let original = build_portfolio_on(pool).await;
    let saved = saving.save(folders[2].path()).await.expect("saved");

    let (pool, restoring) = computer(folders[1].path()).await;
    restoring
        .restore(&RestoreSource::File {
            path: saved.written_to,
        })
        .await
        .expect("restored");

    let restored = open_portfolio(pool, original.main_eur, original.growth_usd);
    assert_golden(&figures(&restored).await);
}

fn assert_golden(actual: &Value) {
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(EXPECTED)
            .expect("tests/golden/expected.json is missing — run with GOLDEN_UPDATE=1 once"),
    )
    .expect("expected.json parses");
    let mut diffs = Vec::new();
    differences("$", &expected, actual, &mut diffs);
    assert!(
        diffs.is_empty(),
        "golden portfolio drifted in {} place(s):\n  {}\n\
         If the entry's Done when names this figure, regenerate with GOLDEN_UPDATE=1.",
        diffs.len(),
        diffs
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

// An account's value and unrealized gain are computed once for the account list and once
// for the account's own page: on the same ledger, read the same day, both views carry the
// same figures.
#[tokio::test]
async fn the_account_list_and_the_account_page_agree_on_value_and_unrealized_gain() {
    let p = build_portfolio().await;
    let details = AccountDetailsUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let summaries = AccountSummaryUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let list = summaries
        .get_account_summaries()
        .await
        .expect("summaries")
        .summaries;

    assert!(list.iter().any(|row| row.id == p.main_eur));
    assert!(list.iter().any(|row| row.id == p.growth_usd));
    for row in &list {
        let page = details
            .get_account_details(&row.id, None)
            .await
            .expect("details");
        assert_eq!(row.total_global_value, page.total_global_value);
        assert_eq!(row.total_unrealized_pnl, page.total_unrealized_pnl);
    }
    assert!(list.iter().all(|row| row.total_global_value != 0));
    assert!(list.iter().any(|row| row.total_unrealized_pnl.is_some()));
}

// An account's value as of a date has three computations: the account's page as of that
// date, the end value of a performance period, and the price movement report around a
// refresh. On the same ledger they give the same figure: every period end of the pinned
// years against the page as of that day, then the page before and after a refresh against
// the report's two columns. Each figure is in its account's currency: the totals in the
// reference currency are pinned by the golden figures.
#[tokio::test]
async fn the_account_page_the_performance_and_the_price_movement_agree_on_value() {
    let p = build_portfolio().await;
    let details = AccountDetailsUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let performance = AccountPerformanceUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let last_day = |year: i64, month: Option<i64>| {
        let (next_year, next_month) = match month {
            Some(month) if month < 12 => (year, month + 1),
            _ => (year + 1, 1),
        };
        jiff::civil::date(next_year as i16, next_month as i8, 1)
            .yesterday()
            .expect("period end")
            .to_string()
    };

    let mut compared = 0;
    for id in [&p.main_eur, &p.growth_usd] {
        let series = serde_json::to_value(
            performance
                .get_account_performance(id, None)
                .await
                .expect("performance"),
        )
        .expect("json");
        for granularity in ["yearly", "monthly"] {
            for period in series[granularity].as_array().expect("periods") {
                let year = period["year"].as_i64().expect("year");
                if year > LAST_PINNED_YEAR {
                    continue;
                }
                let end = last_day(year, period["month"].as_i64());
                let page = details
                    .get_account_details(id, Some(day(&end)))
                    .await
                    .expect("details");
                assert_eq!(
                    Some(page.total_global_value),
                    period["end_value"].as_i64(),
                    "value as of {end}"
                );
                compared += 1;
            }
        }
    }
    assert!(compared > 24, "several years of period ends are compared");

    let mut page_values = Vec::new();
    for moment in ["before", "after"] {
        if moment == "after" {
            let report = refresh_report(&p).await;
            let rows = report["rows"].as_array().expect("rows");
            assert_eq!(rows.len(), 2);
            page_values.push(rows.clone());
        }
        let mut by_name = Vec::new();
        for id in [&p.main_eur, &p.growth_usd] {
            let page = details
                .get_account_details(id, None)
                .await
                .expect("details");
            by_name.push(serde_json::json!({
                "name": page.account_name,
                "value": page.total_global_value,
            }));
        }
        page_values.push(by_name);
    }
    let [before, rows, after] = &page_values[..] else {
        panic!("before, report, after");
    };
    for row in rows {
        let page_value = |pages: &Vec<Value>| {
            pages
                .iter()
                .find(|page| page["name"] == row["name"])
                .map(|page| page["value"].clone())
        };
        assert_eq!(page_value(before), Some(row["before"].clone()));
        assert_eq!(page_value(after), Some(row["after"].clone()));
        assert_ne!(row["before"], row["after"], "the refresh moved the value");
    }
}

// PRF-076/PRF-074 — In/Out is what the owner brought in or took out, everything earned
// is a gain: on every row of every series, the period's gain is its dividends plus its
// P&L, the free shares of the year included.
#[tokio::test]
async fn every_period_gain_is_its_dividends_plus_its_pnl() {
    let p = build_portfolio().await;
    let performance = AccountPerformanceUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let global = GlobalPerformanceUseCase::new(
        p.account_service.clone(),
        p.asset_service.clone(),
        p.currency_service.clone(),
    );
    let mut series = Vec::new();
    for id in [&p.main_eur, &p.growth_usd] {
        series.push(
            performance
                .get_account_performance(id, None)
                .await
                .expect("performance"),
        );
    }
    series.push(
        global
            .get_global_performance(None, None)
            .await
            .expect("global"),
    );

    let mut compared = 0;
    for response in &series {
        for period in response.yearly.iter().chain(response.monthly.iter()) {
            let Some(pop) = &period.period_over_period else {
                continue;
            };
            assert_eq!(
                pop.gain,
                period.dividends + period.pnl,
                "{} {}-{:?}: gain is dividends plus P&L",
                response.account_name,
                period.year,
                period.month
            );
            compared += 1;
        }
    }
    assert!(compared > 24, "several years of periods are compared");
}
