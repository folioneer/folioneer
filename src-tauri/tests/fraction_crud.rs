//! Integration tests for the Fraction (FRA spec, #525): a fraction of a share sold for cash, as a
//! sale's quantity leaves, its cost and result, corrected and removed alone, and an operation
//! group removed as one.
//!
//! Exercises the full stack through the public `folioneer_lib` API:
//! `FractionUseCase` → `AccountService` / `AssetService` → real
//! in-memory SQLite. No mocks — per test-rules.md Tier 3 constraint.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::CorrectionTerms;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{
    AccountError, AccountService, CostBasisMethod, FractionEntry, FractionPart,
    SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository, Transaction,
    TransactionType,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::core::{Event, SideEffectEventBus};
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::fraction::FractionUseCase;
use folioneer_lib::use_cases::transaction::split::{FreeSharesError, SplitError, SplitUseCase};
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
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
    fractions: FractionUseCase,
    splits: SplitUseCase,
    trade: TradeUseCase,
    cash: CashUseCase,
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
        trade: TradeUseCase::new(account_service.clone(), asset_service.clone()),
        fractions: FractionUseCase::new(account_service.clone(), asset_service.clone()),
        splits: SplitUseCase::new(account_service.clone(), asset_service.clone()),
        cash: CashUseCase::new(account_service.clone(), asset_service.clone()),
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
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(10_000),
            None,
        )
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
    ctx.trade
        .buy_holding(
            account,
            TradeFigures {
                asset_id: asset.to_string(),
                date: EntryDate::on_the_day(day(date)),
                quantity: units(quantity),
                unit_price: micro(price),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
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

fn entry(asset: &str, date: &str, quantity: i64, cash: i64) -> FractionEntry {
    FractionEntry {
        asset_id: asset.to_string(),
        date: EntryDate::on_the_day(day(date)),
        quantity,
        cash,
        operation_group_id: None,
        operation_id: None,
        note: None,
    }
}

async fn fraction(
    ctx: &Ctx,
    account: &str,
    asset: &str,
    date: &str,
    quantity: i64,
    cash: i64,
    group: Option<&str>,
) -> Result<Transaction, AccountError> {
    let entry = FractionEntry {
        operation_group_id: group.map(str::to_string),
        ..entry(asset, date, quantity, cash)
    };
    ctx.fractions.record_fraction(account, entry).await
}

/// A Fraction of half a share for 30, recorded alone, that names `operation` (FRA-013A).
fn naming(asset: &str, date: &str, operation: &str) -> FractionEntry {
    FractionEntry {
        operation_id: Some(operation.to_string()),
        ..entry(asset, date, half(), micro(30))
    }
}

/// A 3-for-2 split of `asset` on 2024-06-01, recorded without a fraction.
async fn split(ctx: &Ctx, account: &str, asset: &str) -> Transaction {
    ctx.splits
        .record_split(
            account,
            asset.to_string(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
        )
        .await
        .expect("split")
}

async fn lines(ctx: &Ctx, account: &str, asset: &str) -> Vec<Transaction> {
    ctx.account_service
        .get_transactions(account, asset)
        .await
        .expect("lines")
}

fn group_of(lines: &[Transaction], id: &str) -> Option<String> {
    lines
        .iter()
        .find(|line| line.id == id)
        .expect("the line")
        .operation_group_id
        .clone()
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
            CorrectionTerms {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity: half(),
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: Some(micro(40)),
                note: None,
            },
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

    ctx.fractions
        .remove_operation_group(&account, "g")
        .await
        .expect("removed");

    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10) - half() / 2,
        "only the line outside the group stays"
    );
    let again = ctx.fractions.remove_operation_group(&account, "g").await;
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
            CorrectionTerms {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity,
                unit_price: 0,
                exchange_rate: rate,
                fees,
                total_amount: Some(micro(40)),
                note: None,
            },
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
        .record_withdrawal(
            &account,
            EntryDate::on_the_day(day("2024-06-02")),
            cash,
            None,
        )
        .await
        .expect("all the cash withdrawn");

    let refused = ctx.fractions.remove_operation_group(&account, "g").await;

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

fn part(quantity: i64, cash: i64, date: Option<&str>) -> FractionPart {
    FractionPart {
        quantity,
        cash,
        date: date.map(|date| EntryDate::on_the_day(day(date))),
    }
}

// FRA-024 / FRA-024A / FRA-023 — free shares and their Fraction are recorded in one write in
// one new group: the whole entitlement brought in, the fraction sold from it as a sale under
// FIFO, announced once.
#[tokio::test]
async fn fra_024_free_shares_are_recorded_with_their_fraction() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let account = account(&ctx, CostBasisMethod::Fifo).await;
    buy(&ctx, &account, &a, "2024-01-15", 10, 50).await;
    let mut rx = ctx.bus.subscribe();

    let lines = ctx
        .splits
        .record_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            units(1),
            None,
            part(half(), micro(30), Some("2024-06-05")),
        )
        .await
        .expect("recorded");

    assert_eq!(lines.len(), 2);
    let (free, sold) = (&lines[0], &lines[1]);
    assert_eq!(free.transaction_type, TransactionType::FreeShares);
    assert_eq!(free.quantity, units(1) + half(), "the whole entitlement");
    assert_eq!(sold.transaction_type, TransactionType::Fraction);
    assert_eq!(sold.date, day("2024-06-05"));
    assert_eq!(
        sold.realized_pnl,
        Some(micro(5)),
        "30 for half a share of the oldest lot"
    );
    assert!(free.operation_group_id.is_some());
    assert_eq!(free.operation_group_id, sold.operation_group_id);
    assert_eq!(holding(&ctx, &account, &a).await.0, units(11));
    let updated = rx
        .drain()
        .into_iter()
        .filter(|e| *e == Event::TransactionUpdated)
        .count();
    assert_eq!(updated, 1);
}

// FRA-024 / FRA-025 — a split with its Fraction: previewed with nothing written, then
// recorded in one group, the Fraction on the split's date when none is given.
#[tokio::test]
async fn fra_025_a_split_with_its_fraction_is_previewed_then_recorded() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let preview = ctx
        .splits
        .preview_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            part(half(), micro(20), None),
        )
        .await
        .expect("previewed");
    assert_eq!(preview.quantity, "0.5");
    assert_eq!(preview.date, day("2024-06-01"));
    assert_eq!(preview.cash, micro(20));
    assert_eq!(preview.cost + preview.realized_pnl, micro(20));
    assert_eq!(preview.held_after, "14.5");
    assert_eq!(preview.brought_in, None, "a split's factor gives it");
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "nothing written"
    );

    let lines = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half(), micro(20), None),
        )
        .await
        .expect("recorded");
    assert_eq!(lines[0].transaction_type, TransactionType::Split);
    assert_eq!(lines[1].realized_pnl, Some(preview.realized_pnl));
    assert_eq!(lines[0].operation_group_id, lines[1].operation_group_id);
    assert_eq!(holding(&ctx, &account, &a).await.0, units(15) - half());
}

// FRA-024C — a refused Fraction refuses its operation too: nothing written.
#[tokio::test]
async fn fra_024c_one_refusal_refuses_the_group() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let split = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(units(1), micro(20), None),
        )
        .await;
    assert!(
        matches!(
            split,
            Err(SplitError::Account(AccountError::FractionNotBelowOneShare))
        ),
        "{split:?}"
    );
    let free = ctx
        .splits
        .record_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            units(1),
            None,
            part(half(), 0, None),
        )
        .await;
    assert!(
        matches!(
            free,
            Err(FreeSharesError::Account(
                AccountError::TotalAmountNotPositive
            ))
        ),
        "{free:?}"
    );
    assert_eq!(holding(&ctx, &account, &a).await.0, units(10));
}

// FRA-024B / FRA-024A / FRA-010 / FRA-025 — refused as the group's checks say, previews
// included, nothing written: a Fraction paid before its operation (owner, 2026-11-29), a
// negative quantity delivered, an archived asset. None delivered, the fraction alone, is
// accepted.
#[tokio::test]
async fn fra_024b_a_group_out_of_its_bounds_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let before = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half(), micro(20), Some("2024-05-31")),
        )
        .await;
    assert!(
        matches!(
            before,
            Err(SplitError::Account(
                AccountError::FractionBeforeItsOperation
            ))
        ),
        "{before:?}"
    );
    let previewed = ctx
        .splits
        .preview_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            units(1),
            part(half(), micro(20), Some("2024-05-31")),
        )
        .await;
    assert!(
        matches!(
            previewed,
            Err(FreeSharesError::Account(
                AccountError::FractionBeforeItsOperation
            ))
        ),
        "{previewed:?}"
    );
    let negative = ctx
        .splits
        .record_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            -half(),
            None,
            part(half() + half() / 2, micro(20), None),
        )
        .await;
    assert!(
        matches!(
            negative,
            Err(FreeSharesError::Account(AccountError::QuantityNotPositive))
        ),
        "{negative:?}"
    );
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "nothing written"
    );

    let preview = ctx
        .splits
        .preview_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            0,
            part(half(), micro(20), None),
        )
        .await
        .expect("the fraction alone");
    assert_eq!(preview.held_after, "10");
    assert_eq!(
        preview.brought_in.as_deref(),
        Some("0.5"),
        "the fraction alone"
    );
    assert_eq!(
        holding(&ctx, &account, &a).await.0,
        units(10),
        "a preview writes nothing"
    );

    ctx.asset_service.archive_asset(&a).await.expect("archived");
    let archived = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half(), micro(20), None),
        )
        .await;
    assert!(
        matches!(
            archived,
            Err(SplitError::Account(AccountError::ArchivedAssetSell))
        ),
        "{archived:?}"
    );
}

// FRA-024 / FRA-041 — the group is written with its lines: removing it removes both.
#[tokio::test]
async fn fra_024_the_group_is_written() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let lines = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half(), micro(20), None),
        )
        .await
        .expect("recorded");
    let group = lines[0].operation_group_id.clone().expect("a group");
    ctx.fractions
        .remove_operation_group(&account, &group)
        .await
        .expect("removed");
    assert_eq!(holding(&ctx, &account, &a).await, (units(10), micro(50), 0));
}

// FRA-040 — removing another line of its group leaves the Fraction in place.
#[tokio::test]
async fn fra_040_removing_its_operation_leaves_the_fraction() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let lines = ctx
        .splits
        .record_free_shares_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            units(1),
            None,
            part(half(), micro(20), None),
        )
        .await
        .expect("recorded");

    ctx.account_service
        .cancel_transaction(&account, &lines[0].id)
        .await
        .expect("the free shares removed");

    let left = ctx
        .account_service
        .get_all_transactions_for_account(&account)
        .await
        .expect("read");
    let fraction = left
        .iter()
        .find(|t| t.id == lines[1].id)
        .expect("the Fraction stays");
    assert_eq!(fraction.operation_group_id, lines[1].operation_group_id);
}

// FRA-031 — correcting the operation of a group never changes its Fraction, and keeps its group.
#[tokio::test]
async fn fra_031_its_operation_corrected_leaves_the_fraction() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let lines = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half(), micro(20), None),
        )
        .await
        .expect("recorded");

    let corrected = ctx
        .account_service
        .correct_transaction(
            &account,
            &lines[0].id,
            CorrectionTerms {
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity: 2_000_000,
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: Some("corrected".to_string()),
            },
        )
        .await
        .expect("the split corrected");
    assert_eq!(corrected.operation_group_id, lines[0].operation_group_id);

    let left = ctx
        .account_service
        .get_all_transactions_for_account(&account)
        .await
        .expect("read");
    let fraction = left
        .iter()
        .find(|t| t.id == lines[1].id)
        .expect("the Fraction stays");
    assert_eq!(
        (
            fraction.quantity,
            fraction.total_amount,
            &fraction.operation_group_id
        ),
        (
            lines[1].quantity,
            lines[1].total_amount,
            &lines[1].operation_group_id
        )
    );
}

// FRA-013A / FRA-013B / FRA-023 — a Fraction recorded days after its split names it: the split,
// which had no group, and the Fraction take one new group in the same write, announced once;
// the group is then removed as one (FRA-041).
#[tokio::test]
async fn fra_013b_a_fraction_that_names_its_split_gives_both_one_group() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let split = split(&ctx, &account, &a).await;
    assert_eq!(split.operation_group_id, None);
    let mut rx = ctx.bus.subscribe();

    let sold = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", &split.id))
        .await
        .expect("recorded");

    let group = sold.operation_group_id.clone().expect("a group");
    assert!(!group.is_empty());
    let written = lines(&ctx, &account, &a).await;
    assert_eq!(group_of(&written, &split.id), Some(group.clone()));
    assert_eq!(group_of(&written, &sold.id), Some(group.clone()));
    assert_eq!(holding(&ctx, &account, &a).await.0, units(15) - half());
    let updated = rx
        .drain()
        .into_iter()
        .filter(|e| *e == Event::TransactionUpdated)
        .count();
    assert_eq!(updated, 1, "once for the Fraction and the line it groups");

    ctx.fractions
        .remove_operation_group(&account, &group)
        .await
        .expect("removed as one");
    assert_eq!(holding(&ctx, &account, &a).await.0, units(10));
}

// FRA-013B — an operation that carries a group gives it to the Fraction that names it, which
// is then removed alone, its operation staying (FRA-030, FRA-040).
#[tokio::test]
async fn fra_013b_a_fraction_takes_the_group_its_operation_carries() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let split = ctx
        .splits
        .record_split_with_fraction(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            1_500_000,
            None,
            part(half() / 2, micro(10), None),
        )
        .await
        .expect("split with its fraction")
        .into_iter()
        .find(|line| line.transaction_type == TransactionType::Split)
        .expect("the split");
    let group = split.operation_group_id.clone().expect("its group");
    let before = lines(&ctx, &account, &a).await.len();

    let sold = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", &split.id))
        .await
        .expect("recorded");

    assert_eq!(sold.operation_group_id, Some(group.clone()));
    let grouped = lines(&ctx, &account, &a)
        .await
        .iter()
        .filter(|line| line.operation_group_id.as_ref() == Some(&group))
        .count();
    assert_eq!(grouped, 3, "the split and both Fractions");

    ctx.account_service
        .cancel_transaction(&account, &sold.id)
        .await
        .expect("the Fraction removed alone");
    let left = lines(&ctx, &account, &a).await;
    assert_eq!(group_of(&left, &split.id), Some(group.clone()));
    assert_eq!(left.len(), before, "the split and its own Fraction stay");
    assert!(left.iter().all(|line| line.id != sold.id));
}

// FRA-013A — a Fraction that names an operation is checked as one recorded alone, at any
// date: one paid before its operation's date is recorded (FRA-024B's order is not asked).
#[tokio::test]
async fn fra_013a_a_fraction_dated_before_the_operation_it_names_is_recorded() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let split = split(&ctx, &account, &a).await;

    let sold = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-05-20", &split.id))
        .await
        .expect("recorded");

    assert_eq!(sold.date, day("2024-05-20"));
    assert!(sold.operation_group_id.is_some());
}

// FRA-013A — a group with an operation, and an operation that is unknown, of another account,
// of another asset or no operation at all, are each refused with their own error; FRA-013B — a
// Fraction refused leaves the operation's line as it was.
#[tokio::test]
async fn fra_013a_an_operation_that_cannot_be_named_is_refused() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    buy(&ctx, &account, &b, "2024-01-15", 10, 50).await;
    let split_a = split(&ctx, &account, &a).await;
    let split_b = split(&ctx, &account, &b).await;
    let purchase = lines(&ctx, &account, &a)
        .await
        .into_iter()
        .find(|line| line.transaction_type == TransactionType::Purchase)
        .expect("the purchase");
    let other = ctx
        .account_service
        .create("CTO".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("another account")
        .id;
    ctx.cash
        .record_deposit(
            &other,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(10_000),
            None,
        )
        .await
        .expect("deposit");
    buy(&ctx, &other, &a, "2024-01-15", 10, 50).await;
    let elsewhere = split(&ctx, &other, &a).await;

    for group in ["g", ""] {
        let both = FractionEntry {
            operation_group_id: Some(group.to_string()),
            ..naming(&a, "2024-06-18", &split_a.id)
        };
        let refused = ctx.fractions.record_fraction(&account, both).await;
        assert!(
            matches!(refused, Err(AccountError::FractionGroupAndOperation)),
            "{refused:?}"
        );
    }
    let unknown = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", "no-such-line"))
        .await;
    assert!(
        matches!(unknown, Err(AccountError::FractionOperationNotFound)),
        "{unknown:?}"
    );
    let another_account = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", &elsewhere.id))
        .await;
    assert!(
        matches!(
            another_account,
            Err(AccountError::FractionOperationOfAnotherAccount)
        ),
        "{another_account:?}"
    );
    let another_asset = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", &split_b.id))
        .await;
    assert!(
        matches!(
            another_asset,
            Err(AccountError::FractionOperationOfAnotherAsset)
        ),
        "{another_asset:?}"
    );
    let no_operation = ctx
        .fractions
        .record_fraction(&account, naming(&a, "2024-06-18", &purchase.id))
        .await;
    assert!(
        matches!(
            no_operation,
            Err(AccountError::FractionOperationOfAnotherType)
        ),
        "{no_operation:?}"
    );

    // The Fraction itself refused (one share is no fraction): the split keeps no group.
    let whole = FractionEntry {
        quantity: units(1),
        ..naming(&a, "2024-06-18", &split_a.id)
    };
    let refused = ctx.fractions.record_fraction(&account, whole).await;
    assert!(
        matches!(refused, Err(AccountError::FractionNotBelowOneShare)),
        "{refused:?}"
    );
    let written = lines(&ctx, &account, &a).await;
    assert_eq!(group_of(&written, &split_a.id), None);
    assert_eq!(written.len(), 2, "the purchase and the split, no Fraction");
}

// FRA-025A — a Fraction alone is previewed with the figures recording would give, nothing
// written or announced and its operation given no group; refused as recording would be.
#[tokio::test]
async fn fra_025a_a_fraction_alone_is_previewed_and_writes_nothing() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;
    let split = split(&ctx, &account, &a).await;
    let mut rx = ctx.bus.subscribe();

    let preview = ctx
        .fractions
        .preview_fraction(&account, naming(&a, "2024-06-18", &split.id))
        .await
        .expect("previewed");

    assert_eq!(preview.quantity, "0.5");
    assert_eq!(preview.date, day("2024-06-18"));
    assert_eq!(preview.cash, micro(30));
    assert_eq!(preview.cost + preview.realized_pnl, micro(30));
    assert_eq!(preview.held_after, "14.5");
    assert!(rx.drain().is_empty(), "nothing announced");
    let written = lines(&ctx, &account, &a).await;
    assert_eq!(written.len(), 2, "nothing written");
    assert_eq!(group_of(&written, &split.id), None);

    let refused = ctx
        .fractions
        .preview_fraction(&account, naming(&a, "2024-06-18", "no-such-line"))
        .await;
    assert!(
        matches!(refused, Err(AccountError::FractionOperationNotFound)),
        "{refused:?}"
    );
}

// FRA-025A (#1198) — an account that never moved cash: the preview gives its figures and creates
// no cash asset.
#[tokio::test]
async fn fra_025a_a_preview_before_any_cash_creates_no_cash_asset() {
    let ctx = build_ctx().await;
    let a = asset(&ctx, "AAA").await;
    let account = ctx
        .account_service
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    ctx.trade
        .open_holding(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-01-15")),
            units(10),
            micro(500),
            None,
        )
        .await
        .expect("opened");

    let preview = ctx
        .fractions
        .preview_fraction(&account, entry(&a, "2024-06-18", half(), micro(30)))
        .await
        .expect("previewed");

    assert_eq!(preview.cash, micro(30));
    assert_eq!(preview.cost, micro(25));
    assert_eq!(preview.realized_pnl, micro(5));
    assert_eq!(preview.held_after, "9.5");
    let cash = ctx.asset_service.get_asset_by_id(CASH).await.expect("read");
    assert!(cash.is_none(), "the preview created {cash:?}");
}

// FRA-012 — the group of a Fraction recorded alone is any text, the empty one included, kept
// as given.
#[tokio::test]
async fn fra_012_the_empty_text_is_a_group_as_any_other() {
    let ctx = build_ctx().await;
    let (account, a, _) = seed(&ctx).await;

    let sold = fraction(
        &ctx,
        &account,
        &a,
        "2024-06-01",
        half(),
        micro(30),
        Some(""),
    )
    .await
    .expect("recorded");

    assert_eq!(sold.operation_group_id.as_deref(), Some(""));
}

// FRA-024A / FRA-012 — the preview reads what the operation brings in from its own asset's
// lines: a loose group that another asset's free shares carry brings nothing in.
#[tokio::test]
async fn fra_024a_a_loose_group_of_another_asset_brings_nothing_in() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    buy(&ctx, &account, &b, "2024-02-01", 10, 20).await;
    let group = ctx
        .splits
        .record_free_shares_with_fraction(
            &account,
            b.clone(),
            EntryDate::on_the_day(day("2024-06-01")),
            units(3),
            None,
            part(half(), micro(5), None),
        )
        .await
        .expect("free shares of the other asset")[0]
        .operation_group_id
        .clone()
        .expect("their group");

    let mut loose = entry(&a, "2024-06-18", half(), micro(30));
    loose.operation_group_id = Some(group);
    let preview = ctx
        .fractions
        .preview_fraction(&account, loose)
        .await
        .expect("previewed");

    assert_eq!(preview.brought_in, None);
}

// FRA-013A — the operations a Fraction of an asset may name: its splits and free shares in
// the account, newest first; never a line of another type or of another asset.
#[tokio::test]
async fn fra_013a_the_operations_a_fraction_may_name_are_listed() {
    let ctx = build_ctx().await;
    let (account, a, b) = seed(&ctx).await;
    buy(&ctx, &account, &b, "2024-01-15", 10, 50).await;
    let split_a = split(&ctx, &account, &a).await;
    split(&ctx, &account, &b).await;
    let free = ctx
        .splits
        .record_free_shares(
            &account,
            a.clone(),
            EntryDate::on_the_day(day("2024-07-01")),
            units(1),
            None,
        )
        .await
        .expect("free shares");

    let listed: Vec<String> = ctx
        .fractions
        .fraction_operations(&account, &a)
        .await
        .expect("listed")
        .into_iter()
        .map(|line| line.id)
        .collect();

    assert_eq!(listed, vec![free.id, split_a.id]);
}
