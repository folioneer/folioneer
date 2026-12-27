//! Integration tests for the `record_split` use-case (SPL spec).
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `SplitUseCase` → `AccountService` / `AssetService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint.
//! Mirrors `free_shares_crud.rs`, the sibling zero-cash transaction suite.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository, TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::core::SideEffectEventBus;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::shared::SplitSize;
use folioneer_lib::use_cases::transaction::split::{SplitError, SplitUseCase, StockSplitDraft};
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
    use_case: SplitUseCase,
    trade: TradeUseCase,
    cash: CashUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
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

    let use_case = SplitUseCase::new(account_service.clone(), asset_service.clone());

    let trade = TradeUseCase::new(account_service.clone(), asset_service.clone());

    let cash = CashUseCase::new(account_service.clone(), asset_service.clone());

    Ctx {
        use_case,
        trade,
        cash,
        account_service,
        asset_service,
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

/// Seeds an account holding 10 units of a Stocks asset bought at 50 on
/// 2024-01-15 (cost basis 500), the shared starting position of every test.
async fn seed_held_position(ctx: &Ctx) -> (String, String) {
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

    (account.id, asset.id)
}

// -------------------------------------------------------------------------
// SPL-010/020 — happy-path end-to-end
// -------------------------------------------------------------------------

/// SPL-010/020 — record_split end-to-end: persists a Split transaction packing
/// the micro-scaled factor in `split_factor` with the no-money convention
/// (unit_price=0, exchange_rate=1_000_000, fees=0, total_amount=0,
/// realized_pnl=None); the holding quantity rescales by the factor and the
/// cost basis (vwap numerator) is preserved.
#[tokio::test]
async fn record_split_rescales_quantity_and_preserves_cost_basis() {
    let ctx = build_ctx().await;
    let (account_id, asset_id) = seed_held_position(&ctx).await;

    // SPL-010 — record a 20-for-1 split
    let tx = ctx
        .use_case
        .record_split(
            &account_id,
            asset_id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            micro(20),
            Some("20-for-1".to_string()),
        )
        .await
        .unwrap();

    // SPL-010 — contract packing convention
    assert_eq!(tx.transaction_type, TransactionType::Split);
    assert_eq!(tx.account_id, account_id);
    assert_eq!(tx.asset_id, asset_id);
    assert_eq!(
        (tx.quantity, tx.split_factor),
        (0, Some(micro(20))),
        "the micro-scaled factor is in its own field (SPL-010)"
    );
    assert_eq!(tx.unit_price, 0, "unit_price must be 0 (SPL-010)");
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000 (SPL-010)"
    );
    assert_eq!(tx.fees, 0, "fees must be 0 (SPL-010)");
    assert_eq!(
        tx.total_amount, 0,
        "total_amount must be 0 — a split moves no money (SPL-010)"
    );
    assert!(tx.realized_pnl.is_none(), "realized_pnl must be None");
    assert_eq!(tx.note.as_deref(), Some("20-for-1"));

    // SPL-020 — 10 units @ 50 → 200 units @ 2.50, cost basis 500 preserved
    let holding = ctx
        .account_service
        .get_holding_by_account_asset(&account_id, &asset_id)
        .await
        .unwrap()
        .expect("holding must survive the split");
    assert_eq!(
        holding.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(200)),
        "quantity must rescale by the factor (SPL-020)"
    );
    assert_eq!(
        holding.average_price, 2_500_000,
        "average price must rescale to 2.50 (SPL-020)"
    );
    assert_eq!(
        holding.quantity as i128 * holding.average_price as i128 / 100_000_000,
        micro(500) as i128,
        "cost basis must be preserved across the rescale (SPL-020)"
    );
}

// -------------------------------------------------------------------------
// SPL-011/012/021 — error propagation through the real stack
// -------------------------------------------------------------------------

/// SPL-011 — factor bounds are enforced through the full stack: zero (or
/// negative) factors and the ×1 identity factor are rejected.
#[tokio::test]
async fn record_split_invalid_factor_rejected() {
    let ctx = build_ctx().await;
    let (account_id, asset_id) = seed_held_position(&ctx).await;

    // SPL-011 — factor must be strictly positive
    let err = ctx
        .use_case
        .record_split(
            &account_id,
            asset_id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            0,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            SplitError::Account(AccountError::SplitFactorNotPositive)
        ),
        "expected Account(SplitFactorNotPositive), got: {err:?}"
    );

    // SPL-011 — a ×1 split is a no-op data-entry error
    let err = ctx
        .use_case
        .record_split(
            &account_id,
            asset_id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            micro(1),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, SplitError::Account(AccountError::SplitFactorIsOne)),
        "expected Account(SplitFactorIsOne), got: {err:?}"
    );
}

/// SPL-012 — the cash line cannot be split.
#[tokio::test]
async fn record_split_on_cash_line_rejected() {
    let ctx = build_ctx().await;
    let cash_asset = ctx.asset_service.seed_cash_asset("USD").await.unwrap();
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
        .use_case
        .record_split(
            &account.id,
            cash_asset.id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            micro(2),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, SplitError::Account(AccountError::SplitOnCashAsset)),
        "expected Account(SplitOnCashAsset), got: {err:?}"
    );
}

/// SPL-012 — the chronological replay rejects a split dated where the
/// replayed position quantity is zero (before the first purchase).
#[tokio::test]
async fn record_split_dated_before_position_opens_rejected() {
    let ctx = build_ctx().await;
    let (account_id, asset_id) = seed_held_position(&ctx).await;

    // Position opens 2024-01-15; a split dated 2024-01-10 replays on quantity 0.
    let err = ctx
        .use_case
        .record_split(
            &account_id,
            asset_id.clone(),
            EntryDate::on_the_day(day("2024-01-10")),
            micro(2),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, SplitError::Account(AccountError::ClosedPosition)),
        "expected Account(ClosedPosition), got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// SPL-062 — the split draft check
// -------------------------------------------------------------------------

/// SPL-062 — through the real stack, the check previews the position recording then
/// leaves and writes nothing; an unknown account is refused as recording refuses it.
#[tokio::test]
async fn spl_062_the_split_draft_check_previews_what_recording_leaves() {
    let ctx = build_ctx().await;
    let (account_id, asset_id) = seed_held_position(&ctx).await;
    let draft = |account_id: &str| StockSplitDraft {
        account_id: account_id.to_string(),
        asset_id: asset_id.clone(),
        date: "2024-06-15".to_string(),
        size: SplitSize::Ratio {
            new: Some(3),
            old: Some(2),
        },
        correcting: None,
    };

    let preview = ctx
        .use_case
        .validate_stock_split_draft(draft(&account_id))
        .await
        .expect("a held position can be split");
    let position = preview.position.expect("a new split previews its position");
    assert_eq!(preview.factor, 1_500_000);
    assert_eq!(
        (position.old_quantity, position.old_average_price),
        (
            folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
            micro(50)
        )
    );

    let untouched = ctx
        .account_service
        .get_holding_by_account_asset(&account_id, &asset_id)
        .await
        .unwrap()
        .expect("holding");
    assert_eq!(
        untouched.quantity,
        folioneer_lib::shared::domain::quantity::from_surface(micro(10)),
        "the check writes nothing"
    );

    ctx.use_case
        .record_split(
            &account_id,
            asset_id.clone(),
            EntryDate::on_the_day(day("2024-06-15")),
            preview.factor,
            None,
        )
        .await
        .unwrap();
    let recorded = ctx
        .account_service
        .get_holding_by_account_asset(&account_id, &asset_id)
        .await
        .unwrap()
        .expect("holding");
    assert_eq!(
        (position.new_quantity, position.new_average_price),
        (recorded.quantity, recorded.average_price)
    );

    assert!(ctx
        .use_case
        .validate_stock_split_draft(draft("no-such-account"))
        .await
        .is_err());
}
