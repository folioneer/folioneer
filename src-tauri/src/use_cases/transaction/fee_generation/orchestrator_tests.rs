use super::*;
use crate::context::account::entered;
use crate::context::account::CorrectionTerms;
use crate::context::account::TradeOp;
use crate::context::account::{
    Account, AccountService, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository, TransactionType,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::context::fee_schedule::{FeeFrequency, FeeScheduleError};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use crate::shared::infrastructure::container::AppContainer;
use crate::shared::infrastructure::uow::SqliteTransactionManager;
use crate::use_cases::transaction::fee_schedule::{FeeScheduleCommandError, FeeScheduleUseCase};
use sqlx::sqlite::SqlitePoolOptions;

async fn setup_pool() -> sqlx::Pool<sqlx::Sqlite> {
    let pool = SqlitePoolOptions::new()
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

fn make_account_service(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<AccountService> {
    Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ))
}

/// The fee schedules of `pool`, written through their use case.
fn schedules(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
) -> FeeScheduleUseCase {
    FeeScheduleUseCase::new(account_svc.clone(), fee_schedules(pool))
}

fn fee_schedules(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<FeeScheduleService> {
    AppContainer::build(pool.clone(), None, None, None).fee_schedules
}

/// The generation over the database of `pool`.
fn generation(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
) -> FeeGenerationOrchestrator {
    FeeGenerationOrchestrator::new(
        account_svc.clone(),
        fee_schedules(pool),
        Arc::new(SqliteTransactionManager::new(pool.clone())),
    )
}

fn make_asset_service(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<AssetService> {
    Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ))
}

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

async fn enable_management_fees(svc: &AccountService, account: &Account) -> Account {
    svc.update(
        account.id.clone(),
        account.name.clone(),
        String::new(),
        account.currency.clone(),
        true,
    )
    .await
    .unwrap()
}

async fn seed_stock(asset_svc: &AssetService) -> String {
    seed_stock_as(asset_svc, "FEES").await
}

async fn seed_stock_as(asset_svc: &AssetService, reference: &str) -> String {
    asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: format!("Fee Stock {reference}"),
            reference: reference.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap()
        .id
}

async fn seed_cash(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &AccountService,
    account_id: &str,
) {
    let cash_asset_id = "system-cash-eur".to_string();
    sqlx::query(
            "INSERT OR IGNORE INTO categories (id, name, is_deleted) VALUES ('system-cash-category', 'cash', 0)",
        )
        .execute(pool)
        .await
        .expect("seed cash category");
    sqlx::query(
            "INSERT OR IGNORE INTO assets (id, name, reference, asset_class, category_id, currency, risk_level) \
             VALUES (?, ?, ?, 'Cash', 'system-cash-category', ?, 1)",
        )
        .bind(&cash_asset_id)
        .bind("Cash EUR")
        .bind("EUR")
        .bind("EUR")
        .execute(pool)
        .await
        .expect("seed cash asset");
    account_svc
        .record_deposit(account_id, entered("2020-01-01"), 1_000_000_000_000, None)
        .await
        .expect("seed cash deposit");
}

// FEE-040 — apply_due_fee_deductions: no schedules → no transactions created.
#[tokio::test]
async fn fee_040_no_schedules_no_transactions_created() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let account = account_svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    let result = uc.apply_due_fee_deductions().await;
    assert!(
        result.is_ok(),
        "with no schedules, apply_due_fee_deductions must succeed: {:?}",
        result
    );
    // No ManagementFee transactions should have been created.
    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    assert!(
        txs.iter()
            .all(|t| t.transaction_type != TransactionType::ManagementFee),
        "no ManagementFee transactions should exist"
    );
}

// FEE-040 — at launch, the completed periods of an active schedule are generated.
#[tokio::test]
async fn fee_040_completed_periods_are_generated_at_launch() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-041".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    // Create a monthly schedule starting 2024-01-01.
    // As of 2024-04-01 (3 complete months have passed: Jan, Feb, Mar).
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            1_000_000, // 1% annual
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    uc.apply_due_fee_deductions().await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    // FEE-040 — the periods completed since the schedule started are generated.
    assert!(
        !fee_txs.is_empty(),
        "at least one ManagementFee transaction must be created for completed periods"
    );
}

/// The quantities a monthly schedule at `annual_rate` removes from 1000 shares bought
/// on 2024-01-01, generated up to mid-February 2024.
async fn monthly_removals_from_a_thousand_shares(annual_rate: i64) -> Vec<i64> {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-041-floor".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(1000)),
                unit_price: micro(1),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            annual_rate,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must exist");
    let today = jiff::civil::date(2024, 2, 15);
    generation(&pool, &account_svc)
        .apply_schedule(&schedule, today)
        .await
        .unwrap();
    account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap()
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .map(|t| t.quantity)
        .collect()
}

// FEE-041 — a removal is `floor(held × annual rate ÷ periods)`, floored once: 0.20 % a
// year, monthly, on 1000 shares removes 0.16666666 of a share, and a rate smaller than
// its number of periods still removes its share.
#[tokio::test]
async fn fee_041_a_removal_is_floored_once() {
    assert_eq!(
        monthly_removals_from_a_thousand_shares(200_000).await,
        vec![16_666_666]
    );
    assert_eq!(monthly_removals_from_a_thousand_shares(11).await, vec![916]);
}

// FEE-043 — last_applied_period advances even when a period is skipped.
#[tokio::test]
async fn fee_043_cursor_advances_for_skipped_periods() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-043".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;

    // Create a schedule for a stock that is NOT held (so all periods skip).
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    uc.apply_due_fee_deductions().await.unwrap();

    // Cursor must have advanced past start_date even though all periods were skipped.
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist after skipped periods");
    assert!(
        schedule.last_applied_period.is_some(),
        "last_applied_period must advance even when all periods skipped (FEE-043)"
    );
}

// FEE-070 — a period with nothing held is skipped (not an error).
#[tokio::test]
async fn fee_070_a_period_with_nothing_held_is_skipped() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-047".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;

    // Schedule exists but the asset is never purchased → qty_as_of = 0 for all periods.
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    // Must succeed (not an error) even though all periods are skipped.
    uc.apply_due_fee_deductions().await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    assert!(
        fee_txs.is_empty(),
        "no ManagementFee transactions when holding qty was 0 for all periods (FEE-047)"
    );
}

// FEE-043 — apply_due_fee_deductions is idempotent: re-running on the same
// state produces no additional transactions.
#[tokio::test]
async fn fee_043_a_second_run_generates_nothing_more() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-070".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    uc.apply_due_fee_deductions().await.unwrap();

    let txs_after_first = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let count_after_first = txs_after_first
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .count();

    // Run again — must not create additional transactions.
    uc.apply_due_fee_deductions().await.unwrap();

    let txs_after_second = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let count_after_second = txs_after_second
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .count();

    assert_eq!(
        count_after_first, count_after_second,
        "second run must not create additional ManagementFee transactions (FEE-070)"
    );
}

// FEE-044 — catch-up across long absences: a schedule whose start_date is several
// periods in the past backfills ALL elapsed completed periods at once on a single
// run, each dated at its own boundary, applied sequentially (FEE-041 compounding).
#[tokio::test]
async fn fee_044_backfills_all_elapsed_periods_sequentially() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-044".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // 12% annual, monthly cadence → 1% per period (FEE-041).
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must exist");
    let uc = generation(&pool, &account_svc);
    // Deterministic "today" mid-April 2024 → Jan, Feb, Mar are the only completed periods.
    let today = jiff::civil::date(2024, 4, 15);
    uc.apply_schedule(&schedule, today).await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let mut fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    fee_txs.sort_by_key(|a| a.date);

    // FEE-044 — one deduction per completed elapsed period (Jan, Feb, Mar).
    assert_eq!(
        fee_txs.len(),
        3,
        "expected 3 backfilled deductions, got {}",
        fee_txs.len()
    );
    // FEE-042 — each dated at its own period boundary.
    assert_eq!(
        fee_txs
            .iter()
            .map(|t| t.date.to_string())
            .collect::<Vec<_>>(),
        vec!["2024-01-31", "2024-02-29", "2024-03-31"],
        "deductions must be dated at month-end boundaries (FEE-042)"
    );
    // FEE-041 — sequential per-period reduction compounds (each on the prior reduced base):
    // floor(100 ×1%)=1_000_000; floor(99 ×1%)=990_000; floor(98.01 ×1%)=980_100.
    assert_eq!(
        fee_txs.iter().map(|t| t.quantity).collect::<Vec<_>>(),
        vec![100_000_000, 99_000_000, 98_010_000],
        "per-period removals must compound sequentially (FEE-041)"
    );

    // FEE-043 — cursor lands on the last completed period boundary.
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist");
    assert_eq!(
        after.last_applied_period,
        Some(day("2024-03-31")),
        "cursor must advance to the last completed period (FEE-043)"
    );
}

// FEE-045 — no deductions are generated for periods whose boundary is after end_date.
#[tokio::test]
async fn fee_045_no_deductions_past_end_date() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-045-end".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // end_date 2024-02-15 → only the Jan-31 boundary is on/before it; Feb-29 is after.
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            Some(day("2024-02-15")),
        )
        .await
        .unwrap();

    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must exist");
    let uc = generation(&pool, &account_svc);
    let today = jiff::civil::date(2024, 6, 15);
    uc.apply_schedule(&schedule, today).await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();

    // FEE-045 — only the Jan period (boundary ≤ end_date) is generated.
    assert_eq!(
        fee_txs.len(),
        1,
        "only periods with boundary ≤ end_date generate (FEE-045), got {}",
        fee_txs.len()
    );
    assert_eq!(
        fee_txs[0].date.to_string(),
        "2024-01-31",
        "the single deduction must be the Jan-31 period"
    );
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist");
    assert_eq!(
        after.last_applied_period,
        Some(day("2024-01-31")),
        "cursor stops at the last in-window period boundary (FEE-045)"
    );
}

// FEE-045/061 — an inactive schedule generates nothing (not listed for generation).
#[tokio::test]
async fn fee_045_inactive_schedule_generates_nothing() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-045-inactive".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    // FEE-061 — deactivate the schedule.
    schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            12_000_000,
            None,
            false,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();

    let uc = generation(&pool, &account_svc);
    uc.apply_due_fee_deductions().await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    // FEE-045 — nothing generated while inactive.
    assert!(
        fee_txs.is_empty(),
        "inactive schedule must generate no deductions (FEE-045/061)"
    );
    // The cursor never advanced (the schedule was not processed at all).
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist");
    assert!(!after.active, "schedule must remain inactive");
    assert!(
        after.last_applied_period.is_none(),
        "cursor must not advance for an inactive schedule (FEE-045)"
    );
}

// FEE-047 — oversell-skip subbranch: a backfilled period dated before an already-recorded
// Sell that the removal would starve is SKIPPED (no FeeDeduction), the cursor advances past
// it, and generation continues to later valid periods.
#[tokio::test]
async fn fee_047_oversell_period_is_skipped_and_generation_continues() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-047-oversell".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    // Buy 100, sell ALL 100 mid-March, then re-buy 100 in April.
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-03-15"),
                quantity: from_surface(micro(100)),
                unit_price: micro(60),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-04-10"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must exist");
    let uc = generation(&pool, &account_svc);
    let today = jiff::civil::date(2024, 6, 15);
    // FEE-047 — must not block / error even though Jan & Feb would oversell the Mar-15 sell.
    uc.apply_schedule(&schedule, today).await.unwrap();

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let mut fee_txs: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    fee_txs.sort_by_key(|a| a.date);

    // Jan-31 and Feb-29 are skipped (removing 1 share would starve the 100-share Mar-15 sell);
    // Mar-31 is skipped (holding is 0 after the sell); Apr-30 and May-31 generate normally.
    assert_eq!(
        fee_txs
            .iter()
            .map(|t| t.date.to_string())
            .collect::<Vec<_>>(),
        vec!["2024-04-30", "2024-05-31"],
        "oversell periods must be skipped; only post-rebuy periods generate (FEE-047)"
    );
    // FEE-041 — Apr removes 1% of 100, May removes 1% of the reduced 99.
    assert_eq!(
        fee_txs.iter().map(|t| t.quantity).collect::<Vec<_>>(),
        vec![100_000_000, 99_000_000],
        "surviving deductions follow sequential per-period reduction (FEE-041)"
    );
    // FEE-043 — the cursor still advances past every period, skipped or not.
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist");
    assert_eq!(
        after.last_applied_period,
        Some(day("2024-05-31")),
        "cursor advances past skipped oversell periods (FEE-043/047)"
    );
}

// FEE-047 — a period whose deduction the rules refuse for another reason than an
// oversell (here a date before 1900) is skipped too: the cursor passes it and the
// later periods generate.
#[tokio::test]
async fn fee_047_a_period_the_rules_refuse_is_skipped_and_generation_continues() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-047-refused".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("1899-06-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect_err("the rules take no date before 1900");
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Annually,
            day("1899-06-01"),
            None,
        )
        .await
        .unwrap();
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must exist");
    let uc = generation(&pool, &account_svc);
    let today = jiff::civil::date(2025, 6, 15);

    uc.apply_schedule(&schedule, today)
        .await
        .expect("a refused period stops nothing");

    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fees: Vec<_> = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .map(|t| (t.date.to_string(), t.quantity))
        .collect();
    assert_eq!(fees, vec![("2024-12-31".to_string(), 100 * micro(12))]);
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule must still exist");
    assert_eq!(after.last_applied_period, Some(day("2024-12-31")));
}

// FEE-049 — a schedule whose deduction cannot be saved stops there and is said, its cursor at
// the last period saved; the next schedule is applied to its end.
#[tokio::test]
async fn fee_049_a_schedule_that_fails_does_not_stop_the_next() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let fee_schedules = fee_schedules(&pool);
    let account = account_svc
        .create("Fees".to_string(), String::new(), "EUR".to_string(), true)
        .await
        .expect("account");
    for reference in ["ACM", "BLT"] {
        let stock = seed_stock_as(&asset_svc, reference).await;
        account_svc
            .open_holding(
                &account.id,
                stock.clone(),
                entered("2020-01-01"),
                from_surface(micro(100)),
                micro(5_000),
                1_000_000,
            )
            .await
            .expect("opening balance");
        schedules(&pool, &account_svc)
            .create_fee_schedule(
                &account.id,
                stock,
                12_000_000,
                FeeFrequency::Annually,
                day("2020-01-01"),
                None,
            )
            .await
            .expect("schedule");
    }
    // The first schedule applied: its first period is saved, the storage refuses the next ones.
    let applied = fee_schedules.active().await.expect("schedules");
    let (failing, next) = (&applied[0].asset_id, &applied[1].asset_id);
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER disk_full BEFORE INSERT ON transactions \
         WHEN NEW.asset_id = '{failing}' AND NEW.date > '2020-12-31' \
         BEGIN SELECT RAISE(ABORT, 'disk full'); END"
    )))
    .execute(&pool)
    .await
    .expect("the storage refuses");

    let last_year_end = || {
        let year = jiff::ZonedDateTime::now().date().year();
        jiff::civil::date(year - 1, 12, 31)
    };
    let before = last_year_end();
    let answered = generation(&pool, &account_svc)
        .apply_due_fee_deductions()
        .await;

    assert!(
        matches!(
            answered,
            Err(FeeGenerationError::Account(AccountError::DatabaseError))
        ),
        "{answered:?}"
    );
    let last_applied = |asset: String| {
        let schedules = schedules(&pool, &account_svc);
        let account = account.id.clone();
        async move {
            let schedule = schedules.get_fee_schedule(&account, &asset).await;
            schedule
                .expect("read")
                .expect("schedule")
                .last_applied_period
        }
    };
    assert_eq!(last_applied(failing.clone()).await, Some(day("2020-12-31")));
    let applied_to = last_applied(next.clone()).await.expect("a cursor");
    // The year may change while the test runs.
    assert!(
        [before, last_year_end()].contains(&applied_to),
        "{applied_to}"
    );
}

// FEE-061 — a schedule paused then reactivated is not charged for the pause: its cursor
// passes every period completed before the reactivation, and generation resumes with
// the period that ends next.
#[tokio::test]
async fn fee_061_reactivating_a_schedule_generates_nothing_for_the_pause() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-061".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            12_000_000,
            None,
            false,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();
    let on = |y, m, d| jiff::civil::date(y, m, d);

    let reactivated = schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            12_000_000,
            None,
            true,
            on(2024, 6, 15),
        )
        .await
        .unwrap();

    assert_eq!(reactivated.last_applied_period, Some(day("2024-05-31")));
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule");
    generation(&pool, &account_svc)
        .apply_schedule(&schedule, on(2024, 8, 10))
        .await
        .unwrap();
    let fees: Vec<String> = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap()
        .into_iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .map(|t| t.date.to_string())
        .collect();
    let mut fees = fees;
    fees.sort();
    assert_eq!(
        fees,
        vec!["2024-06-30", "2024-07-31"],
        "January to May are not charged"
    );
}

/// An account with management fees on, cash, 100 shares bought on 2024-01-01 and a
/// monthly schedule of 12 % a year from that day.
async fn scheduled_account(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    name: &str,
) -> (Arc<AccountService>, Account, String) {
    let account_svc = make_account_service(pool);
    let asset_svc = make_asset_service(pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(name.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    (account_svc, account, stock_id)
}

/// Generates the schedule's due periods as of `today`.
async fn generate(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
    account: &Account,
    stock_id: &str,
    today: (i16, i8, i8),
) {
    let schedule = schedules(pool, account_svc)
        .get_fee_schedule(&account.id, stock_id)
        .await
        .unwrap()
        .expect("schedule");
    let today = jiff::civil::date(today.0, today.1, today.2);
    generation(pool, account_svc)
        .apply_schedule(&schedule, today)
        .await
        .unwrap();
}

/// The fee deductions of the account, oldest first.
async fn deductions(
    account_svc: &AccountService,
    account: &Account,
) -> Vec<crate::context::account::Transaction> {
    let mut fees: Vec<_> = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap()
        .into_iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .collect();
    fees.sort_by_key(|a| a.date);
    fees
}

// FEE-043 / FEE-049 — a deduction is saved with the cursor that passes it: refused its
// cursor, the second period leaves no deduction and is generated at the next run, while
// the first, deleted meanwhile, does not come back.
#[tokio::test]
async fn fee_043_a_generated_deduction_is_saved_with_its_cursor_or_not_at_all() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-043-cursor").await;
    sqlx::query(
        "CREATE TRIGGER refuse_cursor BEFORE INSERT ON fee_catch_up_positions \
             WHEN NEW.last_applied_period > '2024-01-31' \
             BEGIN SELECT RAISE(ABORT, 'cursor refused'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let schedule = || async {
        schedules(&pool, &account_svc)
            .get_fee_schedule(&account.id, &stock_id)
            .await
            .unwrap()
            .expect("schedule")
    };
    let dates = || async {
        deductions(&account_svc, &account)
            .await
            .into_iter()
            .map(|t| t.date.to_string())
            .collect::<Vec<_>>()
    };
    let today = jiff::civil::date(2024, 3, 15);
    let orchestrator = generation(&pool, &account_svc);

    let refused = orchestrator.apply_schedule(&schedule().await, today).await;
    assert!(refused.is_err());
    assert_eq!(dates().await, vec!["2024-01-31"]);
    assert_eq!(
        schedule().await.last_applied_period,
        Some(day("2024-01-31"))
    );

    let first = deductions(&account_svc, &account).await.remove(0);
    account_svc
        .cancel_transaction(&account.id, &first.id)
        .await
        .unwrap();
    sqlx::query("DROP TRIGGER refuse_cursor")
        .execute(&pool)
        .await
        .unwrap();
    orchestrator
        .apply_schedule(&schedule().await, today)
        .await
        .expect("the refused period is generated");

    assert_eq!(dates().await, vec!["2024-02-29"]);
    assert_eq!(
        schedule().await.last_applied_period,
        Some(day("2024-02-29"))
    );
}

// FEE-048A (#460) — a period whose deduction the account already holds, its cursor
// behind it, is settled: no second deduction, no error, and the cursor moves past it.
#[tokio::test]
async fn fee_048a_a_period_already_deducted_is_settled() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-048A").await;
    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;
    sqlx::query("DELETE FROM fee_catch_up_positions")
        .execute(&pool)
        .await
        .unwrap();

    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;

    assert_eq!(deductions(&account_svc, &account).await.len(), 2);
    let after = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule");
    assert_eq!(after.last_applied_period, Some(day("2024-02-29")));
}

// FEE-043 / FEE-063 — a generated deduction the user edits or deletes is not generated
// again: the cursor stays where it was.
#[tokio::test]
async fn fee_043_a_deleted_or_edited_generated_deduction_is_not_generated_again() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-043-deleted").await;
    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;
    let generated = deductions(&account_svc, &account).await;
    assert_eq!(
        generated
            .iter()
            .map(|t| t.date.to_string())
            .collect::<Vec<_>>(),
        vec!["2024-01-31", "2024-02-29"]
    );

    account_svc
        .cancel_transaction(&account.id, &generated[0].id)
        .await
        .unwrap();
    account_svc
        .correct_transaction(
            &account.id,
            &generated[1].id,
            CorrectionTerms {
                date: entered("2024-02-28"),
                quantity: generated[1].quantity,
                unit_price: 0,
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;

    assert_eq!(
        deductions(&account_svc, &account)
            .await
            .iter()
            .map(|t| t.date.to_string())
            .collect::<Vec<_>>(),
        vec!["2024-02-28"],
        "nothing is generated again"
    );
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule");
    assert_eq!(schedule.last_applied_period, Some(day("2024-02-29")));
}

// FEE-062 — deleting a schedule stops generation and leaves what it generated.
#[tokio::test]
async fn fee_062_generated_deductions_remain_after_the_schedule_is_deleted() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-062").await;
    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;

    schedules(&pool, &account_svc)
        .delete_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap();

    assert_eq!(deductions(&account_svc, &account).await.len(), 2);
    assert!(schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .is_none());
    let active = fee_schedules(&pool).active().await.unwrap();
    assert!(active.is_empty());
}

// FEE-070 — while nothing is held the schedule charges nothing and stays active; it
// resumes by itself once the asset is held again.
#[tokio::test]
async fn fee_070_the_schedule_stays_active_and_resumes_when_the_asset_is_held_again() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-070-resumes").await;
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-20"),
                quantity: from_surface(micro(100)),
                unit_price: micro(60),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    generate(&pool, &account_svc, &account, &stock_id, (2024, 3, 15)).await;
    assert!(deductions(&account_svc, &account).await.is_empty());
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .expect("schedule");
    assert!(schedule.active);

    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-03-20"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    generate(&pool, &account_svc, &account, &stock_id, (2024, 4, 15)).await;

    assert_eq!(
        deductions(&account_svc, &account)
            .await
            .iter()
            .map(|t| (t.date.to_string(), t.quantity))
            .collect::<Vec<_>>(),
        vec![("2024-03-31".to_string(), 100 * micro(1))]
    );
}

// FEE-077 — with the account's parameter off, a schedule that exists stays readable,
// editable and deletable; only creating one is refused.
#[tokio::test]
async fn fee_077_a_schedule_stays_editable_and_deletable_with_the_parameter_off() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-077-off").await;
    account_svc
        .update(
            account.id.clone(),
            account.name.clone(),
            String::new(),
            account.currency.clone(),
            false,
        )
        .await
        .unwrap();

    let edited = schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            6_000_000,
            None,
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .expect("editable");
    assert_eq!(edited.annual_rate_percent_micros, 6_000_000);
    assert!(schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .is_some());
    schedules(&pool, &account_svc)
        .delete_fee_schedule(&account.id, &stock_id)
        .await
        .expect("deletable");
    let refused = schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect_err("creating is refused");
    assert!(
        matches!(
            refused,
            FeeScheduleCommandError::Account(AccountError::ManagementFeesDisabled)
        ),
        "{refused:?}"
    );
}

// FEE-032 — an edit is refused for a rate that is not positive or an end date not
// after the start; a schedule is refused for an unknown account, and accepted whatever
// its asset is — here the cash line, which is never charged.
#[tokio::test]
async fn fee_032_what_a_schedule_refuses_on_edit_and_on_creation() {
    let pool = setup_pool().await;
    let (account_svc, account, stock_id) = scheduled_account(&pool, "FEE-032").await;

    let rate = schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            0,
            None,
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .expect_err("a rate of zero");
    let end = schedules(&pool, &account_svc)
        .update_fee_schedule(
            &account.id,
            &stock_id,
            12_000_000,
            Some(day("2024-01-01")),
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .expect_err("an end date on the start date");
    let unknown_account = schedules(&pool, &account_svc)
        .create_fee_schedule(
            "no-such-account",
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect_err("an unknown account");
    let any_asset = schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            "system-cash-eur".to_string(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await;

    assert!(
        matches!(
            rate,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::RateNotPositive)
        ),
        "{rate:?}"
    );
    assert!(
        matches!(
            end,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::EndBeforeStart)
        ),
        "{end:?}"
    );
    assert!(
        matches!(
            unknown_account,
            FeeScheduleCommandError::Account(AccountError::AccountNotFound { .. })
        ),
        "{unknown_account:?}"
    );
    assert!(any_asset.is_ok(), "{any_asset:?}");
}

// FEE-064 — creating, editing, pausing, reactivating and deleting a schedule each
// announce that the fee schedules changed.
#[tokio::test]
async fn fee_064_every_change_of_a_schedule_is_announced() {
    use crate::core::{Event, SideEffectEventBus};
    let pool = setup_pool().await;
    let (_, account, stock_id) = scheduled_account(&pool, "FEE-064").await;
    let bus = Arc::new(SideEffectEventBus::new());
    let container = AppContainer::build(pool, None, None, Some(Arc::clone(&bus)));
    let schedules = FeeScheduleUseCase::new(container.account_service, container.fee_schedules);
    let mut announced = bus.subscribe();
    let mut heard = |what: &'static str| {
        assert_eq!(
            announced.drain(),
            vec![Event::FeeScheduleUpdated],
            "{what} is not announced"
        );
    };

    schedules
        .update_fee_schedule(
            &account.id,
            &stock_id,
            6_000_000,
            None,
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();
    heard("an edit");
    schedules
        .update_fee_schedule(
            &account.id,
            &stock_id,
            6_000_000,
            None,
            false,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();
    heard("a pause");
    schedules
        .update_fee_schedule(
            &account.id,
            &stock_id,
            6_000_000,
            None,
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();
    heard("a reactivation");
    schedules
        .delete_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap();
    heard("a deletion");
    schedules
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    heard("a creation");
}

// FEE-079 — a schedule on the cash line charges nothing: each of its periods is
// skipped, and its cursor passes them.
#[tokio::test]
async fn fee_079_a_schedule_on_the_cash_line_charges_nothing() {
    let pool = setup_pool().await;
    let (account_svc, account, _) = scheduled_account(&pool, "FEE-079-cash").await;
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            "system-cash-eur".to_string(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect("accepted");

    generate(
        &pool,
        &account_svc,
        &account,
        "system-cash-eur",
        (2024, 3, 15),
    )
    .await;

    assert!(deductions(&account_svc, &account).await.is_empty());
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, "system-cash-eur")
        .await
        .unwrap()
        .expect("schedule");
    assert_eq!(schedule.last_applied_period, Some(day("2024-02-29")));
}

// FEE-079 — a schedule for an asset that does not exist is not kept.
#[tokio::test]
async fn fee_079_a_schedule_for_an_asset_that_does_not_exist_is_not_kept() {
    let pool = setup_pool().await;
    let (account_svc, account, _) = scheduled_account(&pool, "FEE-079-unknown").await;

    let refused = schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            "no-such-asset".to_string(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .expect_err("not kept");

    assert!(
        matches!(
            refused,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::DatabaseError)
        ),
        "{refused:?}"
    );
    assert!(schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, "no-such-asset")
        .await
        .unwrap()
        .is_none());
}

// FEE-078 — schedules of a disabled account are paused (skipped, cursor
// untouched); re-enabling backfills the paused periods on the next run.
#[tokio::test]
async fn fee_078_disabled_account_pauses_generation_and_reenabling_backfills() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);
    let stock_id = seed_stock(&asset_svc).await;
    let account = account_svc
        .create(
            "FEE-078".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    seed_cash(&pool, &account_svc, &account.id).await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock_id.clone(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(100)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock_id.clone(),
            12_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    // Disable the mechanism, then run the catch-up: nothing generates.
    account_svc
        .update(
            account.id.clone(),
            account.name.clone(),
            String::new(),
            account.currency.clone(),
            false,
        )
        .await
        .unwrap();
    let uc = generation(&pool, &account_svc);
    uc.apply_due_fee_deductions().await.unwrap();
    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    assert!(
        txs.iter()
            .all(|t| t.transaction_type != TransactionType::ManagementFee),
        "paused account must generate nothing"
    );
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        schedule.last_applied_period, None,
        "cursor must not advance while paused"
    );

    // Re-enable and run again: the paused periods backfill.
    enable_management_fees(&account_svc, &account).await;
    uc.apply_due_fee_deductions().await.unwrap();
    let txs = account_svc
        .get_all_transactions_for_account(&account.id)
        .await
        .unwrap();
    let fee_count = txs
        .iter()
        .filter(|t| t.transaction_type == TransactionType::ManagementFee)
        .count();
    assert!(fee_count > 0, "re-enabling must backfill paused periods");
    let schedule = schedules(&pool, &account_svc)
        .get_fee_schedule(&account.id, &stock_id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        schedule.last_applied_period.is_some(),
        "cursor advances after backfill"
    );
}

// FEE-042 — the period a date falls in ends on the last day of its month, of its
// quarter (March, June, September, December) or of its year; the next period starts
// the day after.
#[test]
fn fee_042_a_period_ends_with_its_month_its_quarter_or_its_year() {
    let day = |year: i16, month: i8, day: i8| Some(jiff::civil::date(year, month, day));
    let quarter_end_of_month = [3, 3, 3, 6, 6, 6, 9, 9, 9, 12, 12, 12];
    for (month, quarter_end) in (1..=12).zip(quarter_end_of_month) {
        let last_day = if matches!(quarter_end, 6 | 9) { 30 } else { 31 };
        assert_eq!(
            FeeFrequency::Quarterly.period_end_containing(day(2025, month, 15).unwrap()),
            day(2025, quarter_end, last_day),
            "month {month}"
        );
    }
    // The last day of a quarter is in it; the next day is in the next.
    assert_eq!(
        FeeFrequency::Quarterly.period_end_containing(day(2025, 3, 31).unwrap()),
        day(2025, 3, 31)
    );
    assert_eq!(
        FeeFrequency::Quarterly.period_end_containing(day(2025, 4, 1).unwrap()),
        day(2025, 6, 30)
    );
    assert_eq!(
        FeeFrequency::Monthly.period_end_containing(day(2024, 2, 10).unwrap()),
        day(2024, 2, 29)
    );
    assert_eq!(
        FeeFrequency::Monthly.period_end_containing(day(2025, 12, 31).unwrap()),
        day(2025, 12, 31)
    );
    assert_eq!(
        FeeFrequency::Annually.period_end_containing(day(2025, 5, 1).unwrap()),
        day(2025, 12, 31)
    );
    assert_eq!(
        FeeFrequency::Quarterly.next_period_end(day(2025, 12, 31).unwrap()),
        day(2026, 3, 31)
    );
}
