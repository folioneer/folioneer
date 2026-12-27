use super::*;
use crate::context::account::entered;
use crate::context::account::TradeOp;
use crate::context::account::{Account, AccountService};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use crate::shared::infrastructure::container::AppContainer;
use sqlx::sqlite::SqlitePoolOptions;

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

async fn make_pool() -> sqlx::Pool<sqlx::Sqlite> {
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

async fn setup(
    pool: &sqlx::Pool<sqlx::Sqlite>,
) -> (Arc<AccountService>, FeeScheduleUseCase, String) {
    let container = AppContainer::build(pool.clone(), None, None, None);
    let svc = container.account_service;
    let schedules = FeeScheduleUseCase::new(svc.clone(), container.fee_schedules);
    let asset_id = "test-asset-id".to_string();
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&asset_id)
    .bind("TestAsset")
    .bind("TST")
    .bind("Stocks")
    .bind("default-uncategorized")
    .bind("USD")
    .bind(1_i64)
    .execute(pool)
    .await
    .expect("seed asset row");
    (svc, schedules, asset_id)
}

fn fee_schedules(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<FeeScheduleService> {
    AppContainer::build(pool.clone(), None, None, None).fee_schedules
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

/// Seeds the system Cash Asset row + a large Deposit so existing buy/sell tests can
/// satisfy CSH-041 (purchase eligibility). Bypasses `AssetService` because these tests
/// only construct an `AccountService`.
async fn seed_cash_for_account(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    svc: &AccountService,
    account_id: &str,
    currency: &str,
) {
    let cash_asset_id = format!("system-cash-{}", currency.to_lowercase());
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
    .bind(format!("Cash {}", currency.to_uppercase()))
    .bind(currency.to_uppercase())
    .bind(currency)
    .execute(pool)
    .await
    .expect("seed cash asset");
    svc.record_deposit(account_id, entered("2020-01-01"), 1_000_000_000_000, None)
        .await
        .expect("seed cash deposit");
}

// -------------------------------------------------------------------------
// FEE-030/031/032/033/034 — create_fee_schedule
// -------------------------------------------------------------------------

// FEE-030 — create_fee_schedule persists the schedule and returns it.
#[tokio::test]
async fn fee_030_create_fee_schedule_returns_schedule() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Schedule Acct".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let schedule = schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000, // 1%
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    assert_eq!(schedule.account_id, account.id);
    assert_eq!(schedule.asset_id, asset_id);
    assert_eq!(schedule.annual_rate_percent_micros, 1_000_000);
    assert!(matches!(schedule.frequency, FeeFrequency::Monthly));
    assert!(schedule.active);
    assert!(schedule.last_applied_period.is_none());
}

// FEE-033 — creating a schedule persists it but removes NO shares; the holding
// quantity is unchanged after create_fee_schedule (deductions come only from
// generation, FEE-04x).
#[tokio::test]
async fn fee_033_create_fee_schedule_removes_no_shares() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE-033".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Establish a holding of 100 units.
    svc.buy_holding(
        &account.id,
        TradeOp {
            asset_id: asset_id.clone(),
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

    let quantity_before = svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap()
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must exist after buy")
        .quantity;

    // Create a schedule with a start_date well in the past — if creation itself
    // removed shares (or eagerly generated), the quantity would drop here.
    schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000, // 1%
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let quantity_after = svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap()
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must still exist after create_fee_schedule")
        .quantity;

    // FEE-033 — schedule creation removes no shares.
    assert_eq!(
        quantity_after, quantity_before,
        "create_fee_schedule must not remove any shares (FEE-033)"
    );
}

// FEE-031 — ScheduleAlreadyExists when a schedule exists for the (account, asset) pair.
#[tokio::test]
async fn fee_031_create_fee_schedule_rejects_duplicate() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Dup Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let err = schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            2_000_000,
            FeeFrequency::Quarterly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::ScheduleAlreadyExists)
        ),
        "expected ScheduleAlreadyExists, got: {err:?}"
    );
}

// FEE-032 — RateNotPositive when annual_rate_percent_micros <= 0.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_zero_rate() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Rate Zero".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            0,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::RateNotPositive)
        ),
        "expected RateNotPositive, got: {err:?}"
    );
}

// FEE-032 — RateAboveHundred when rate > 100_000_000.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_rate_above_hundred() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Rate High".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            100_000_001,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::RateAboveHundred)
        ),
        "expected RateAboveHundred, got: {err:?}"
    );
}

// FEE-032 — EndBeforeStart when end_date <= start_date.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_end_before_start() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "End Before".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-12-01"),
            Some(day("2024-01-01")),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::EndBeforeStart)
        ),
        "expected EndBeforeStart, got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// FEE-060/061 — update_fee_schedule
// -------------------------------------------------------------------------

// FEE-060 — update_fee_schedule returns the updated schedule.
#[tokio::test]
async fn fee_060_update_fee_schedule_returns_updated_schedule() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Update Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let updated = schedules
        .update_fee_schedule(
            &account.id,
            &asset_id,
            2_000_000,
            Some(day("2025-12-31")),
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();

    assert_eq!(updated.annual_rate_percent_micros, 2_000_000);
    assert_eq!(updated.end_date, Some(day("2025-12-31")));
    assert!(updated.active);
    // FEE-061 — frequency and start_date are NOT changed by update.
    assert!(matches!(updated.frequency, FeeFrequency::Monthly));
    assert_eq!(updated.start_date, day("2024-01-01"));
}

// FEE-060 — ScheduleNotFound when no schedule exists for the pair.
#[tokio::test]
async fn fee_060_update_fee_schedule_rejects_missing_schedule() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "NoSched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = schedules
        .update_fee_schedule(
            &account.id,
            &asset_id,
            1_000_000,
            None,
            true,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::FeeSchedule(FeeScheduleError::ScheduleNotFound)
        ),
        "expected ScheduleNotFound, got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// FEE-062 — delete_fee_schedule
// -------------------------------------------------------------------------

// FEE-062 — delete_fee_schedule succeeds and the schedule is gone.
#[tokio::test]
async fn fee_062_delete_fee_schedule_removes_schedule() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Del Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    schedules
        .delete_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();

    let found = schedules
        .get_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();
    assert!(found.is_none(), "schedule must be absent after delete");
}

// FEE-062 — delete_fee_schedule is a no-op when no schedule exists (silent).
#[tokio::test]
async fn fee_062_delete_fee_schedule_is_silent_on_missing() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Del None".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    // Should not error when no schedule exists.
    schedules
        .delete_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();
}

// -------------------------------------------------------------------------
// FEE-030 (read) — get_fee_schedule
// -------------------------------------------------------------------------

// FEE-030 — get_fee_schedule returns None when no schedule exists.
#[tokio::test]
async fn fee_030_get_fee_schedule_returns_none_when_absent() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Get None".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let found = schedules
        .get_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();
    assert!(found.is_none());
}

// FEE-030 — get_fee_schedule returns the schedule when it exists.
#[tokio::test]
async fn fee_030_get_fee_schedule_returns_schedule_when_present() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Get Present".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    schedules
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_500_000,
            FeeFrequency::Quarterly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();

    let found = schedules
        .get_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();
    assert!(found.is_some());
    let schedule = found.unwrap();
    assert_eq!(schedule.annual_rate_percent_micros, 1_500_000);
    assert!(matches!(schedule.frequency, FeeFrequency::Quarterly));
}

// FEE-077 — create_fee_schedule rejects when the account has the mechanism disabled
#[tokio::test]
async fn fee_077_create_fee_schedule_rejects_disabled_account() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let account = svc
        .create("Gated".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = schedules
        .create_fee_schedule(
            &account.id,
            asset_id,
            1_000_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            FeeScheduleCommandError::Account(AccountError::ManagementFeesDisabled)
        ),
        "got: {err:?}"
    );
}

// FEE-074 — the scoped query returns only the given account's active
// schedules: another account's active schedule and the account's own
// inactive schedule are both excluded.
#[tokio::test]
async fn fee_074_the_active_schedules_of_an_account_exclude_other_accounts_and_inactive() {
    let pool = make_pool().await;
    let (svc, schedules, asset_id) = setup(&pool).await;
    let second_asset_id = "test-asset-id-2".to_string();
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&second_asset_id)
    .bind("TestAsset2")
    .bind("TST2")
    .bind("Stocks")
    .bind("default-uncategorized")
    .bind("USD")
    .bind(1_i64)
    .execute(&pool)
    .await
    .expect("seed second asset row");

    let target = svc
        .create(
            "Target".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let target = enable_management_fees(&svc, &target).await;
    let other = svc
        .create("Other".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let other = enable_management_fees(&svc, &other).await;

    schedules
        .create_fee_schedule(
            &target.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap();
    schedules
        .create_fee_schedule(
            &target.id,
            second_asset_id.clone(),
            2_000_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap();
    schedules
        .update_fee_schedule(
            &target.id,
            &second_asset_id,
            2_000_000,
            None,
            false,
            jiff::ZonedDateTime::now().date(),
        )
        .await
        .unwrap();
    schedules
        .create_fee_schedule(
            &other.id,
            asset_id.clone(),
            3_000_000,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap();

    let schedules = fee_schedules(&pool)
        .active_of_account(&target.id)
        .await
        .unwrap();
    assert_eq!(
        schedules.len(),
        1,
        "only the target account's active schedule must return, got: {schedules:?}"
    );
    assert_eq!(schedules[0].account_id, target.id);
    assert_eq!(schedules[0].asset_id, asset_id);
    assert!(schedules[0].active);
}
