//! Integration tests for the Fraction (FRA spec, #525): a fraction of a share sold for cash, as a
//! sale's quantity leaves, its cost and result, corrected and removed alone, and an operation
//! group removed as one.
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `ShareExchangeUseCase` → `AccountService` / `AssetService` / `CurrencyService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint.

use folioneer_lib::context::account::{
    AccountError, AccountService, CostBasisMethod, SqliteAccountRepository,
    SqliteHoldingRepository, SqliteTransactionRepository, TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::use_cases::holding_transaction::HoldingTransactionUseCase;
use std::sync::Arc;

const CASH: &str = "system-cash-eur";

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

fn units(v: i64) -> i64 {
    folioneer_lib::shared::domain::quantity::from_surface(micro(v))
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
    recording: HoldingTransactionUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
    bus: Arc<SideEffectEventBus>,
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
    Ctx {
        recording: HoldingTransactionUseCase::new(account_service.clone(), asset_service.clone()),
        account_service,
        asset_service,
        bus,
    }
}

async fn asset(ctx: &Ctx, reference: &str) -> String {
    asset_in(ctx, reference, "EUR").await
}

async fn asset_in(ctx: &Ctx, reference: &str, currency: &str) -> String {
    ctx.asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: format!("Company {reference}"),
            reference: reference.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 4,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap()
        .id
}

/// An EUR account with 10 000 deposited, under `method`.
async fn account(ctx: &Ctx, method: CostBasisMethod) -> String {
    let account = ctx
        .account_service
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    ctx.recording
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(10_000), None)
        .await
        .unwrap();
    if method == CostBasisMethod::Fifo {
        ctx.account_service
            .change_cost_basis_method(&account.id, method)
            .await
            .unwrap();
    }
    account.id
}

async fn buy(ctx: &Ctx, account: &str, asset: &str, date: &str, quantity: i64, price: i64) {
    ctx.recording
        .buy_holding(
            account,
            asset.to_string(),
            date.to_string(),
            units(quantity),
            micro(price),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
}

async fn holding(ctx: &Ctx, account: &str, asset: &str) -> (i64, i64, i64) {
    ctx.account_service
        .get_holding_by_account_asset(account, asset)
        .await
        .unwrap()
        .map(|h| (h.quantity, h.average_price, h.total_realized_pnl))
        .unwrap_or((0, 0, 0))
}

/// An EUR account holding 10 of A bought at 50 (cost 500), and asset B.
async fn seed(ctx: &Ctx) -> (String, String, String) {
    let a = asset(ctx, "AAA").await;
    let b = asset(ctx, "BBB").await;
    let account = account(ctx, CostBasisMethod::WeightedAverage).await;
    buy(ctx, &account, &a, "2024-01-15", 10, 50).await;
    (account, a, b)
}

fn half() -> i64 {
    units(1) / 2
}

async fn fraction(
    ctx: &Ctx,
    account: &str,
    asset: &str,
    date: &str,
    quantity: i64,
    cash: i64,
    group: Option<&str>,
) -> Result<folioneer_lib::context::account::Transaction, AccountError> {
    ctx.recording
        .record_fraction(
            account,
            asset.to_string(),
            date.to_string(),
            quantity,
            cash,
            group.map(str::to_string),
            None,
        )
        .await
}

// FRA-020 / FRA-021 — a Fraction sells its fraction at the average price: the cash comes in,
// the fraction leaves at its cost, and the difference is realized.
#[tokio::test]
async fn fra_021_a_fraction_leaves_at_its_cost_and_realizes_the_rest() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let cash_before = holding(&ctx, &account, CASH).await.0;

    let sold = fraction(&ctx, &account, &a, "2024-06-01", half(), micro(30), None)
        .await
        .expect("recorded");

    assert_eq!(sold.transaction_type, TransactionType::Fraction);
    assert_eq!(
        sold.realized_pnl,
        Some(micro(5)),
        "30 for half a share at 50"
    );
    assert_eq!(
        holding(&ctx, &account, &a).await,
        (units(10) - half(), micro(50), micro(5))
    );
    assert_eq!(
        holding(&ctx, &account, CASH).await.0,
        cash_before + micro(30)
    );
}

// FRA-010 / FRA-011 — a fraction of one share or more, none, or more than is held is refused.
#[tokio::test]
async fn fra_010_a_fraction_out_of_its_bounds_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    let whole = fraction(&ctx, &account, &a, "2024-06-01", units(1), micro(30), None).await;
    assert!(
        matches!(whole, Err(AccountError::FractionNotBelowOneShare)),
        "{whole:?}"
    );
    let none = fraction(&ctx, &account, &a, "2024-06-01", 0, micro(30), None).await;
    assert!(
        matches!(none, Err(AccountError::QuantityNotPositive)),
        "{none:?}"
    );
    let on_cash = fraction(&ctx, &account, CASH, "2024-06-01", half(), micro(30), None).await;
    assert!(
        matches!(on_cash, Err(AccountError::TradeOnCashAsset)),
        "{on_cash:?}"
    );
    let no_cash = fraction(&ctx, &account, &a, "2024-06-01", half(), 0, None).await;
    assert!(
        matches!(no_cash, Err(AccountError::TotalAmountNotPositive)),
        "{no_cash:?}"
    );
    let not_held = fraction(&ctx, &account, &b, "2024-06-01", half(), micro(30), None).await;
    assert!(
        matches!(not_held, Err(AccountError::ClosedPosition)),
        "{not_held:?}"
    );
}

// FRA-021 — under FIFO the fraction leaves from the oldest lot.
#[tokio::test]
async fn fra_021_under_fifo_the_fraction_leaves_from_the_oldest_lot() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let account = account(&ctx, CostBasisMethod::Fifo).await;
    buy(&ctx, &account, &a, "2024-01-10", 2, 100).await;
    buy(&ctx, &account, &a, "2024-02-10", 3, 200).await;

    let sold = fraction(&ctx, &account, &a, "2024-06-01", half(), micro(80), None)
        .await
        .expect("recorded");

    assert_eq!(
        sold.realized_pnl,
        Some(micro(30)),
        "80 for half a share at 100"
    );
}

// FRA-030 / FRA-040 — a Fraction is corrected and removed on its own, as a transaction.
#[tokio::test]
async fn fra_030_a_fraction_is_corrected_and_removed_alone() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let sold = fraction(&ctx, &account, &a, "2024-06-01", half(), micro(30), None)
        .await
        .expect("recorded");

    let corrected = ctx
        .account_service
        .correct_transaction(
            &account,
            &sold.id,
            "2024-06-01".to_string(),
            half(),
            0,
            1_000_000,
            0,
            Some(micro(40)),
            None,
        )
        .await
        .expect("corrected");
    assert_eq!(corrected.realized_pnl, Some(micro(15)));

    ctx.account_service
        .cancel_transaction(&account, &sold.id)
        .await
        .expect("removed");
    assert_eq!(holding(&ctx, &account, &a).await, (units(10), micro(50), 0));
}

// FRA-041 — removing an operation group removes every line that carries it, in one write;
// a group no line carries is refused.
#[tokio::test]
async fn fra_041_a_group_is_removed_as_one() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    fraction(
        &ctx,
        &account,
        &a,
        "2024-06-01",
        half(),
        micro(30),
        Some("g"),
    )
    .await
    .expect("first");
    fraction(
        &ctx,
        &account,
        &a,
        "2024-06-02",
        half() / 2,
        micro(10),
        Some("g"),
    )
    .await
    .expect("second");
    fraction(
        &ctx,
        &account,
        &a,
        "2024-06-03",
        half() / 2,
        micro(10),
        None,
    )
    .await
    .expect("alone");

    ctx.recording
        .remove_operation_group(&account, "g")
        .await
        .expect("removed");

    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10) - half() / 2,
        "only the line outside the group stays"
    );
    let again = ctx.recording.remove_operation_group(&account, "g").await;
    assert!(
        matches!(again, Err(AccountError::OperationGroupNotFound)),
        "{again:?}"
    );
}

// FRA-023 — recording a Fraction publishes `TransactionUpdated` once.
#[tokio::test]
async fn fra_023_a_fraction_is_announced_once() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let mut rx = ctx.bus.subscribe();
    fraction(&ctx, &account, &a, "2024-06-01", half(), micro(30), None)
        .await
        .expect("recorded");
    let updated = rx
        .drain()
        .into_iter()
        .filter(|e| *e == Event::TransactionUpdated)
        .count();
    assert_eq!(updated, 1);
}

// FRA-030 — a corrected Fraction keeps its group, stays below one share, and is refused with
// fees or a rate other than one.
#[tokio::test]
async fn fra_030_a_corrected_fraction_keeps_its_group_and_its_bounds() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let sold = fraction(
        &ctx,
        &account,
        &a,
        "2024-06-01",
        half(),
        micro(30),
        Some("g"),
    )
    .await
    .expect("recorded");
    let correct = |quantity: i64, rate: i64, fees: i64| {
        ctx.account_service.correct_transaction(
            &account,
            &sold.id,
            "2024-06-01".to_string(),
            quantity,
            0,
            rate,
            fees,
            Some(micro(40)),
            None,
        )
    };

    let whole = correct(units(1), 1_000_000, 0).await;
    assert!(
        matches!(whole, Err(AccountError::FractionNotBelowOneShare)),
        "{whole:?}"
    );
    let with_fees = correct(half(), 1_000_000, micro(3)).await;
    assert!(
        matches!(with_fees, Err(AccountError::FractionWithFeesOrRate)),
        "{with_fees:?}"
    );
    let at_a_rate = correct(half(), 2_000_000, 0).await;
    assert!(
        matches!(at_a_rate, Err(AccountError::FractionWithFeesOrRate)),
        "{at_a_rate:?}"
    );
    let corrected = correct(half(), 1_000_000, 0).await.expect("corrected");
    assert_eq!(corrected.operation_group_id.as_deref(), Some("g"));
    assert_eq!(corrected.realized_pnl, Some(micro(15)));
}

// FRA-041 — a group whose removal would leave a later withdrawal short of cash is refused,
// every line kept.
#[tokio::test]
async fn fra_041_a_refused_group_removal_removes_nothing() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    fraction(
        &ctx,
        &account,
        &a,
        "2024-06-01",
        half(),
        micro(30),
        Some("g"),
    )
    .await
    .expect("recorded");
    let cash = holding(&ctx, &account, CASH).await.0;
    ctx.account_service
        .record_withdrawal(&account, "2024-06-02".to_string(), cash, None)
        .await
        .expect("all the cash withdrawn");

    let refused = ctx.recording.remove_operation_group(&account, "g").await;

    assert!(
        matches!(refused, Err(AccountError::InsufficientCash { .. })),
        "{refused:?}"
    );
    assert_eq!(holding(&ctx, &account, &a).await.0, units(10) - half());
}

// FRA-023 — removing a Fraction is announced once.
#[tokio::test]
async fn fra_023_a_removal_is_announced_once() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let sold = fraction(
        &ctx,
        &account,
        &a,
        "2024-06-01",
        half(),
        micro(30),
        Some("g"),
    )
    .await
    .expect("recorded");
    let mut rx = ctx.bus.subscribe();
    ctx.account_service
        .cancel_transaction(&account, &sold.id)
        .await
        .expect("removed");
    assert_eq!(
        rx.drain()
            .into_iter()
            .filter(|e| *e == Event::TransactionUpdated)
            .count(),
        1
    );
}
