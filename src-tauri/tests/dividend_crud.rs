//! Integration tests for the `record_dividend` use-case and the DIV read-model fields
//! (DIV-023, DIV-024, DIV-026, DIV-027, DIV-070, DIV-071, DIV-073).
//!
//! All tests exercise the full stack through the public `folioneer_lib` API:
//! `IncomeUseCase` → `AccountService` / `AssetService` → real in-memory
//! SQLite. No mocks — per test-rules.md Tier 3 constraint.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::AmountPaid;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
    TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::use_cases::portfolio::account_details::AccountDetailsUseCase;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use std::sync::Arc;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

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

struct Ctx {
    use_case: CorrectionUseCase,
    trade: TradeUseCase,
    income: IncomeUseCase,
    cash: CashUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    details_use_case: AccountDetailsUseCase,
}

async fn build_ctx() -> Ctx {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());

    let account_service = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let asset_service = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );

    let currency_service = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    let use_case = CorrectionUseCase::new(account_service.clone(), asset_service.clone());
    let trade = TradeUseCase::new(account_service.clone(), asset_service.clone());
    let income = IncomeUseCase::new(account_service.clone(), asset_service.clone());
    let cash = CashUseCase::new(account_service.clone(), asset_service.clone());
    let details_use_case = AccountDetailsUseCase::new(
        account_service.clone(),
        asset_service.clone(),
        currency_service,
    );

    Ctx {
        use_case,
        trade,
        income,
        cash,
        account_service,
        asset_service,
        details_use_case,
    }
}

fn stocks_asset_dto(name: &str, reference: &str, currency: &str) -> CreateAssetDTO {
    CreateAssetDTO {
        kind: None,
        name: name.to_string(),
        reference: reference.to_string(),
        isin: None,
        class: AssetClass::Stocks,
        currency: currency.to_string(),
        risk_level: 2,
        category_id: SYSTEM_CATEGORY_ID.to_string(),
        exchange: None,
        interest_bearing: false,
    }
}

// -------------------------------------------------------------------------
// DIV-023 — happy-path end-to-end
// -------------------------------------------------------------------------

/// DIV-023 — record_dividend end-to-end: persists a Dividend transaction with
/// asset_id = paying asset, type = Dividend, fees = 0, realized_pnl = None,
/// total_amount in account currency.
#[tokio::test]
async fn record_dividend_end_to_end_persists_correct_fields() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "My Account".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    // Seed cash and buy to establish the holding.
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let tx = ctx
        .income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(
                micro(200),
                None, // 200 USD dividend
                None,
            ), // the rate is 1 (same currency)
            Some("Q2".to_string()),
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::Dividend);
    assert_eq!(tx.asset_id, asset.id, "asset_id must be the paying asset");
    assert_eq!(tx.account_id, account.id);
    assert_eq!(tx.total_amount, micro(200));
    assert_eq!(tx.fees, 0);
    assert!(
        tx.realized_pnl.is_none(),
        "dividend realized_pnl must be None"
    );
    assert_eq!(tx.note.as_deref(), Some("Q2"));
}

/// DIV-024 — after a dividend, the paying asset's holding quantity, average_price,
/// and total_realized_pnl are unchanged.
#[tokio::test]
async fn record_dividend_leaves_paying_asset_holding_unchanged() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let holdings_before = ctx
        .account_service
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let paying_before = holdings_before
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("paying asset holding must exist before dividend");
    let qty_before = paying_before.quantity;
    let vwap_before = paying_before.average_price;
    let pnl_before = paying_before.total_realized_pnl;

    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let holdings_after = ctx
        .account_service
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let paying_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("paying asset holding must still exist after dividend");

    assert_eq!(
        paying_after.quantity, qty_before,
        "quantity must be unchanged"
    );
    assert_eq!(
        paying_after.average_price, vwap_before,
        "average_price must be unchanged"
    );
    assert_eq!(
        paying_after.total_realized_pnl, pnl_before,
        "realized_pnl must be unchanged"
    );
}

/// DIV-027 — recording a dividend must not create or modify any AssetPrice row.
#[tokio::test]
async fn record_dividend_does_not_create_asset_price_row() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let latest_price = ctx.asset_service.get_latest_price(&asset.id).await.unwrap();
    assert!(
        latest_price.is_none(),
        "recording a dividend must not create any AssetPrice row (DIV-027)"
    );
}

// -------------------------------------------------------------------------
// DIV-011 — error propagation (representative variant: AssetNotFound)
// -------------------------------------------------------------------------

/// DIV-011 — AccountNotFound surfaces through the full stack.
#[tokio::test]
async fn record_dividend_account_not_found_propagates() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();

    let err = ctx
        .income
        .record_dividend(
            "nonexistent-account",
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(100), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap_err();

    use folioneer_lib::context::account::AccountError;
    use folioneer_lib::use_cases::transaction::income::DividendError;
    assert!(
        matches!(
            err,
            DividendError::Account(AccountError::AccountNotFound { .. })
        ),
        "expected Application(AccountNotFound), got: {err:?}"
    );
}

/// DIV-011 — AssetNotHeld: asset exists but is not held in this account.
#[tokio::test]
async fn record_dividend_asset_not_held_propagates() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = ctx
        .income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(100), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap_err();

    use folioneer_lib::use_cases::transaction::income::{DividendError, DividendTask};
    assert!(
        matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// DIV-026 — TransactionUpdated event is published on success
// -------------------------------------------------------------------------

/// DIV-026 — recording a dividend publishes the TransactionUpdated event.
#[tokio::test]
async fn record_dividend_publishes_transaction_updated_event() {
    use folioneer_lib::context::account::{
        AccountService, SqliteAccountRepository, SqliteHoldingRepository,
        SqliteTransactionRepository,
    };
    use folioneer_lib::context::asset::{
        AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository,
        SqliteAssetRepository,
    };
    use folioneer_lib::core::SideEffectEventBus;

    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();

    let account_service = Arc::new(
        AccountService::new(
            Box::new(SqliteAccountRepository::new(pool.clone())),
            Box::new(SqliteHoldingRepository::new(pool.clone())),
            Box::new(SqliteTransactionRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let asset_service = Arc::new(
        AssetService::new(
            Box::new(SqliteAssetRepository::new(pool.clone())),
            Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
            Box::new(SqliteAssetPriceRepository::new(pool.clone())),
        )
        .with_event_bus(Arc::clone(&bus)),
    );
    let trade = TradeUseCase::new(account_service.clone(), asset_service.clone());
    let income = IncomeUseCase::new(account_service.clone(), asset_service.clone());
    let cash = CashUseCase::new(account_service.clone(), asset_service.clone());

    let asset = asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    // Drain the AssetUpdated event from create_asset.
    rx.drain();

    let account = account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();
    // Drain AccountUpdated.
    rx.drain();

    cash.record_deposit(
        &account.id,
        EntryDate::on_the_day(day("2024-01-01")),
        micro(1_000),
        None,
    )
    .await
    .unwrap();
    // Drain TransactionUpdated from deposit.
    rx.drain();

    trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Drain TransactionUpdated from buy.
    rx.drain();

    income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    // The next event must be TransactionUpdated (DIV-026).
    let event = rx
        .drain()
        .pop()
        .expect("expected an event after record_dividend");
    use folioneer_lib::core::event_bus::Event;
    assert_eq!(
        event,
        Event::TransactionUpdated,
        "record_dividend must publish TransactionUpdated (DIV-026)"
    );
}

// -------------------------------------------------------------------------
// DIV-070 — HoldingDetail.dividends_received
// -------------------------------------------------------------------------

/// DIV-070 — dividends_received = 0 when no dividend recorded for a holding.
#[tokio::test]
async fn dividends_received_is_zero_when_no_dividend() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("AAPL holding must be in response");
    assert_eq!(
        holding.dividends_received, 0,
        "dividends_received must be 0 when no dividend recorded (DIV-070)"
    );
}

/// DIV-070 — dividends_received = sum of dividend total_amounts for the (account, asset) pair.
#[tokio::test]
async fn dividends_received_sums_all_dividends_for_the_holding() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(2_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    // Record two dividends: 200 + 150 = 350 total.
    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-03-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();
    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(150), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("AAPL holding must be in response");
    assert_eq!(
        holding.dividends_received,
        micro(350),
        "dividends_received must sum all dividend total_amounts (DIV-070)"
    );
}

/// DIV-070 — dividends_received for a different (account, asset) pair is 0 (isolation).
#[tokio::test]
async fn dividends_received_scoped_to_account_asset_pair() {
    let ctx = build_ctx().await;
    let asset_a = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let asset_b = ctx
        .asset_service
        .create_asset(stocks_asset_dto("MSFT", "MSFT", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(5_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset_a.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset_b.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-16")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(5)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    // Only record a dividend for asset_a.
    ctx.income
        .record_dividend(
            &account.id,
            asset_a.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    let holding_b = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset_b.id)
        .expect("MSFT holding must be in response");
    assert_eq!(
        holding_b.dividends_received, 0,
        "dividends_received for MSFT must be 0 — dividend was only for AAPL (DIV-070)"
    );
}

// -------------------------------------------------------------------------
// DIV-071 — HoldingDetail.total_return_pct
// -------------------------------------------------------------------------

/// DIV-071 — total_return_pct is None when performance_pct is None (no price recorded).
#[tokio::test]
async fn total_return_pct_is_none_when_no_price_recorded() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("AAPL holding must be in response");
    // No price recorded → performance_pct is None → total_return_pct must also be None (DIV-071).
    assert!(
        holding.performance_pct.is_none(),
        "performance_pct must be None when no price recorded"
    );
    assert!(
        holding.total_return_pct.is_none(),
        "total_return_pct must be None when performance_pct is None (DIV-071)"
    );
}

/// DIV-071 — total_return_pct = (unrealized_pnl + dividends_received) × 100 / cost_basis.
/// Setup: 10 units bought at 50 USD (cost_basis = 500), current price = 60 USD,
/// unrealized_pnl = (60 - 50) × 10 = 100, dividends = 200,
/// total_return_pct = (100 + 200) × 100 / 500 = 60_000_000 micro-percent.
#[tokio::test]
async fn total_return_pct_combines_unrealized_pnl_and_dividends() {
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    // Record a price of 60 USD per share.
    ctx.asset_service
        .record_asset_price(&asset.id, day("2024-06-01"), 60.0)
        .await
        .unwrap();

    // Record a dividend of 200 USD.
    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("AAPL holding must be in response");

    // unrealized_pnl = (60 - 50) × 10 = 100 USD = 100_000_000 micros
    // cost_basis = 50 × 10 = 500 USD = 500_000_000 micros
    // dividends_received = 200 USD = 200_000_000 micros
    // total_return_pct = (100_000_000 + 200_000_000) × 100 / 500_000_000 = 60_000_000 micro-%
    assert_eq!(
        holding.dividends_received,
        micro(200),
        "dividends_received must be 200 USD"
    );
    assert_eq!(
        holding.total_return_pct,
        Some(60_000_000),
        "total_return_pct must be 60% (DIV-071)"
    );
}

// -------------------------------------------------------------------------
// DIV-073 — AccountDetailsResponse.total_dividends_received
// -------------------------------------------------------------------------

/// DIV-073 — total_dividends_received = 0 when no dividends recorded.
#[tokio::test]
async fn total_dividends_received_is_zero_when_none() {
    let ctx = build_ctx().await;
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    assert_eq!(
        resp.total_dividends_received, 0,
        "total_dividends_received must be 0 when no dividends recorded (DIV-073)"
    );
}

/// DIV-073 — total_dividends_received = sum across ALL the account's dividend transactions.
#[tokio::test]
async fn total_dividends_received_sums_all_account_dividends() {
    let ctx = build_ctx().await;
    let asset_a = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let asset_b = ctx
        .asset_service
        .create_asset(stocks_asset_dto("MSFT", "MSFT", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();

    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(10_000),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset_a.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset_b.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-16")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(5)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    // Dividend from AAPL: 200
    ctx.income
        .record_dividend(
            &account.id,
            asset_a.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();
    // Dividend from MSFT: 75
    ctx.income
        .record_dividend(
            &account.id,
            asset_b.id.clone(),
            EntryDate::on_the_day(day("2024-06-20")),
            AmountPaid::new(micro(75), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .details_use_case
        .get_account_details(&account.id, None)
        .await
        .unwrap();

    assert_eq!(
        resp.total_dividends_received,
        micro(275),
        "total_dividends_received must sum all dividend transactions (DIV-073)"
    );
}

// -------------------------------------------------------------------------
// #774 — DIV-011 / DIV-040: held on the dividend's date or before it
// -------------------------------------------------------------------------

/// One unit of `asset` bought or sold on `date` at 100.
async fn trade(ctx: &Ctx, account_id: &str, asset_id: &str, date: &str, buy: bool) -> String {
    let quantity = folioneer_lib::shared::domain::quantity::from_surface(micro(1));
    let (id, date) = (asset_id.to_string(), date.to_string());
    let recorded = if buy {
        ctx.trade
            .buy_holding(
                account_id,
                TradeFigures {
                    asset_id: id.clone(),
                    date: EntryDate::on_the_day(day(&date)),
                    quantity,
                    unit_price: micro(100),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
    } else {
        ctx.trade
            .sell_holding(
                account_id,
                TradeFigures {
                    asset_id: id.clone(),
                    date: EntryDate::on_the_day(day(&date)),
                    quantity,
                    unit_price: micro(100),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
    };
    recorded.expect("trade").id
}

/// A dividend's or a trade's date moved to `date`, its figures kept.
async fn move_to(
    ctx: &Ctx,
    account_id: &str,
    transaction_id: &str,
    date: &str,
    dividend: bool,
) -> Result<(), folioneer_lib::context::account::AccountError> {
    let (quantity, unit_price) = if dividend {
        (micro(2), 0)
    } else {
        (
            folioneer_lib::shared::domain::quantity::from_surface(micro(1)),
            micro(100),
        )
    };
    ctx.use_case
        .correct_transaction(
            account_id,
            transaction_id,
            CorrectionFields {
                date: EntryDate::on_the_day(day(date)),
                quantity,
                unit_price,
                currency: None,
                exchange_rate: Some(micro(1)),
                fees: 0,
                total: None,
                note: None,
            },
        )
        .await
        .map(|_| ())
}

/// DIV-011 / DIV-040 (#774) — a dividend paid after the whole position was sold is
/// recorded, and corrected to any date from the first holding on; correcting it to a date
/// before the asset was first held is refused.
#[tokio::test]
async fn div_040_a_dividend_follows_the_first_holding_not_the_position() {
    use folioneer_lib::context::account::AccountError;
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("Paid", "PAID", "EUR"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    trade(&ctx, &account.id, &asset.id, "2024-02-01", true).await;
    trade(&ctx, &account.id, &asset.id, "2024-05-01", false).await;

    let dividend = ctx
        .income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-05-15")),
            AmountPaid::new(micro(2), None, Some(micro(1))),
            None,
        )
        .await
        .expect("paid after the sale");
    move_to(&ctx, &account.id, &dividend.id, "2024-06-01", true)
        .await
        .expect("still after the first holding");
    let refused = move_to(&ctx, &account.id, &dividend.id, "2024-01-15", true)
        .await
        .unwrap_err();
    assert!(
        matches!(refused, AccountError::DividendBeforeHolding),
        "{refused:?}"
    );
}

/// DIV-040 (#774) — a change to another transaction that would leave a dividend dated
/// before the asset was first held is refused: the purchase moved after it, or cancelled.
/// A sale moved before the dividend is accepted.
#[tokio::test]
async fn div_040_another_transaction_s_change_never_leaves_a_dividend_before_any_holding() {
    use folioneer_lib::context::account::AccountError;
    let ctx = build_ctx().await;
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("Paid", "PAID", "EUR"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(1_000),
            None,
        )
        .await
        .unwrap();
    let purchase = trade(&ctx, &account.id, &asset.id, "2024-02-01", true).await;
    let sale = trade(&ctx, &account.id, &asset.id, "2024-05-01", false).await;
    ctx.income
        .record_dividend(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2024-04-01")),
            AmountPaid::new(micro(2), None, Some(micro(1))),
            None,
        )
        .await
        .expect("held on its date");

    move_to(&ctx, &account.id, &sale, "2024-03-01", false)
        .await
        .expect("a sale moved before the dividend is accepted");
    move_to(&ctx, &account.id, &sale, "2024-05-01", false)
        .await
        .expect("back");

    let moved = move_to(&ctx, &account.id, &purchase, "2024-04-15", false)
        .await
        .unwrap_err();
    assert!(
        matches!(moved, AccountError::DividendBeforeHolding),
        "{moved:?}"
    );

    ctx.use_case
        .cancel_transaction(&account.id, &sale)
        .await
        .expect("the sale goes");
    let cancelled = ctx
        .use_case
        .cancel_transaction(&account.id, &purchase)
        .await
        .unwrap_err();
    assert!(
        matches!(cancelled, AccountError::DividendBeforeHolding),
        "{cancelled:?}"
    );
}

// -------------------------------------------------------------------------
// #734 — DIV-041, DIV-051
// -------------------------------------------------------------------------

/// An account in USD holding 10 AAPL bought at 50, with 100 of cash left and a dividend of
/// 200 on 2024-06-15. Returns the account's id and the dividend's id.
async fn account_with_a_dividend(ctx: &Ctx) -> (String, String) {
    let asset = ctx
        .asset_service
        .create_asset(stocks_asset_dto("AAPL", "AAPL", "USD"))
        .await
        .unwrap();
    let account = ctx
        .account_service
        .create(
            "Portfolio".to_string(),
            String::new(),
            "USD".to_string(),
            false,
        )
        .await
        .unwrap();
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(600),
            None,
        )
        .await
        .unwrap();
    ctx.trade
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-15")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let dividend = ctx
        .income
        .record_dividend(
            &account.id,
            asset.id,
            EntryDate::on_the_day(day("2024-06-15")),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .unwrap();
    (account.id, dividend.id)
}

/// DIV-051 — a dividend counts in the account's global value through the cash it credits.
#[tokio::test]
async fn div_051_a_dividend_is_in_the_global_value_through_its_cash() {
    let ctx = build_ctx().await;
    let (account_id, dividend_id) = account_with_a_dividend(&ctx).await;
    let with = ctx
        .details_use_case
        .get_account_details(&account_id, None)
        .await
        .unwrap()
        .total_global_value;

    ctx.use_case
        .cancel_transaction(&account_id, &dividend_id)
        .await
        .expect("nothing spends the dividend");
    let without = ctx
        .details_use_case
        .get_account_details(&account_id, None)
        .await
        .unwrap()
        .total_global_value;

    assert_eq!(with - without, micro(200));
}

/// DIV-041 — deleting a dividend whose cash a later debit spent is refused, and the
/// dividend stays; once nothing spends it, it is deleted.
#[tokio::test]
async fn div_041_a_dividend_whose_cash_was_spent_cannot_be_deleted() {
    let ctx = build_ctx().await;
    let (account_id, dividend_id) = account_with_a_dividend(&ctx).await;
    let withdrawal = ctx
        .cash
        .record_withdrawal(
            &account_id,
            EntryDate::on_the_day(day("2024-07-01")),
            micro(250),
            None,
        )
        .await
        .expect("100 of cash and 200 of dividend");

    let refused = ctx
        .use_case
        .cancel_transaction(&account_id, &dividend_id)
        .await
        .expect_err("the withdrawal spent the dividend");
    assert!(
        matches!(
            refused,
            folioneer_lib::context::account::AccountError::InsufficientCash { .. }
        ),
        "{refused:?}"
    );
    assert!(ctx
        .account_service
        .get_transaction_by_id(&dividend_id)
        .await
        .unwrap()
        .is_some());

    ctx.use_case
        .cancel_transaction(&account_id, &withdrawal.id)
        .await
        .unwrap();
    ctx.use_case
        .cancel_transaction(&account_id, &dividend_id)
        .await
        .expect("nothing spends it any more");
}
