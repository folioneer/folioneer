use super::*;
use crate::context::account::entered;
use crate::context::account::TradeOp;
use crate::context::account::{
    AccountService, HoldingNote, HoldingNoteRepository, SqliteAccountRepository,
    SqliteHoldingNoteRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::context::fee_schedule::FeeFrequency;
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use crate::shared::infrastructure::container::AppContainer;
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

/// The units of work over `pool`.
fn unit_manager(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<dyn TransactionManager> {
    Arc::new(crate::shared::infrastructure::uow::SqliteTransactionManager::new(pool.clone()))
}

fn deletion(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    accounts: Arc<AccountService>,
) -> AccountDeletionUseCase {
    let services = AppContainer::build(pool.clone(), None, None, None);
    AccountDeletionUseCase::new(
        accounts,
        unit_manager(pool),
        services.fee_schedules,
        services.holding_notes,
    )
}

fn fee_schedules(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<FeeScheduleService> {
    AppContainer::build(pool.clone(), None, None, None).fee_schedules
}

/// A schedule of the cash line, its cursor on 2024-01-31.
async fn scheduled(pool: &sqlx::Pool<sqlx::Sqlite>, account_id: &str) {
    let schedules = fee_schedules(pool);
    schedules
        .create(
            account_id,
            "system-cash-eur".to_string(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2024-01-01"),
            None,
        )
        .await
        .unwrap();
    schedules
        .advance_cursor(account_id, "system-cash-eur", day("2024-01-31"))
        .await
        .unwrap();
}

/// How many rows of `table` the account has.
async fn rows_of(pool: &sqlx::Pool<sqlx::Sqlite>, table: &str, account_id: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM {table} WHERE account_id = ?"
    )))
    .bind(account_id)
    .fetch_one(pool)
    .await
    .expect("counted")
}

/// An EUR account funded with one deposit.
async fn funded_account(pool: &sqlx::Pool<sqlx::Sqlite>) -> (Arc<AccountService>, String) {
    let account_svc = make_account_service(pool);
    make_asset_service(pool)
        .seed_cash_asset("EUR")
        .await
        .unwrap();
    let account = account_svc
        .create("Gone".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    account_svc
        .record_deposit(&account.id, entered("2020-01-01"), 1_000_000, None)
        .await
        .unwrap();
    (account_svc, account.id)
}

// ACC-005 / ACC-006 — the account is deleted with its holdings and its transactions; the
// assets stay.
#[tokio::test]
async fn acc_005_acc_006_an_account_is_deleted_with_its_holdings_and_transactions() {
    let pool = setup_pool().await;
    let (account_svc, account_id) = funded_account(&pool).await;
    let uc = deletion(&pool, account_svc.clone());

    uc.delete_account(&account_id).await.unwrap();

    let found = account_svc.get_by_id(&account_id).await.unwrap();
    assert!(found.is_none());
    assert_eq!(rows_of(&pool, "transactions", &account_id).await, 0);
    assert_eq!(rows_of(&pool, "holdings", &account_id).await, 0);
    let cash: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM assets WHERE reference = 'EUR'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cash, 1, "the cash asset stays");
}

// ACC-006A — the account's holding notes are deleted by name, not by the database's cascade,
// turned off here.
#[tokio::test]
async fn acc_006a_an_account_is_deleted_with_its_holding_notes() {
    let pool = setup_pool().await;
    let (account_svc, account_id) = funded_account(&pool).await;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .unwrap();
    let note = HoldingNote::new(account_id.clone(), "acm".into(), "Keep".into(), None, None);
    SqliteHoldingNoteRepository::new(pool.clone())
        .upsert(&note.unwrap())
        .await
        .unwrap();
    assert_eq!(rows_of(&pool, "holding_notes", &account_id).await, 1);

    deletion(&pool, account_svc)
        .delete_account(&account_id)
        .await
        .unwrap();

    assert_eq!(rows_of(&pool, "holding_notes", &account_id).await, 0);
}

// ACC-006A — the account's fee schedules and their cursors are deleted by name, not by the
// database's cascade, turned off here.
#[tokio::test]
async fn acc_006a_an_account_is_deleted_with_its_fee_schedules_and_their_cursors() {
    let pool = setup_pool().await;
    let (account_svc, account_id) = funded_account(&pool).await;
    scheduled(&pool, &account_id).await;
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&pool)
        .await
        .unwrap();

    deletion(&pool, account_svc)
        .delete_account(&account_id)
        .await
        .unwrap();

    assert_eq!(rows_of(&pool, "fee_schedules", &account_id).await, 0);
    assert_eq!(
        rows_of(&pool, "fee_catch_up_positions", &account_id).await,
        0
    );
}

// ACC-006A / ADR-006 — a deletion that fails midway removes nothing: the account keeps
// its transactions, its holdings and its fee schedules.
#[tokio::test]
async fn acc_006a_a_deletion_that_fails_midway_leaves_the_account_whole() {
    let pool = setup_pool().await;
    let (account_svc, account_id) = funded_account(&pool).await;
    scheduled(&pool, &account_id).await;
    sqlx::query(
        "CREATE TRIGGER refuse_account_delete BEFORE DELETE ON accounts \
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let uc = deletion(&pool, account_svc.clone());

    let err = uc.delete_account(&account_id).await.unwrap_err();

    assert!(matches!(err, AccountError::DatabaseError), "{err:?}");
    let found = account_svc.get_by_id(&account_id).await.unwrap();
    assert!(found.is_some());
    assert_eq!(
        rows_of(&pool, "transactions", &account_id).await,
        1,
        "nothing removed"
    );
    assert_eq!(
        rows_of(&pool, "holdings", &account_id).await,
        1,
        "nothing removed"
    );
    for table in ["fee_schedules", "fee_catch_up_positions"] {
        assert_eq!(
            rows_of(&pool, table, &account_id).await,
            1,
            "nothing removed from {table}"
        );
    }
}

fn make_asset_service(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<AssetService> {
    Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ))
}

fn base_asset_dto() -> CreateAssetDTO {
    CreateAssetDTO {
        kind: None,
        name: "Test Asset".to_string(),
        reference: "TST".to_string(),
        isin: None,
        class: AssetClass::Stocks,
        currency: "USD".to_string(),
        risk_level: 1,
        category_id: SYSTEM_CATEGORY_ID.to_string(),
        exchange: None,
        interest_bearing: false,
    }
}

// ACC-020 — empty account returns zero counts
#[tokio::test]
async fn test_get_summary_empty_account_returns_zero_counts() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let account = account_svc
        .create(
            "Empty Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let uc = deletion(&pool, account_svc);
    let summary = uc.get_summary(&account.id).await.unwrap();

    assert_eq!(summary.holding_count, 0);
    assert_eq!(summary.transaction_count, 0);
}

// ACC-020 — account with one buy returns holding_count=1, transaction_count=1
#[tokio::test]
async fn test_get_summary_one_buy_returns_one_holding_one_transaction() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);

    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create(
            "Test Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    // Cash is now a Holding (CSH-090): seed it before any purchase so CSH-041 holds.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2020-01-01"), 1_000_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: entered("2026-01-01"),
                quantity: from_surface(1_000_000),
                unit_price: 10_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc = deletion(&pool, account_svc);
    let summary = uc.get_summary(&account.id).await.unwrap();

    // 2 holdings (asset + cash), 2 transactions (Purchase + Deposit) — Cash is a Holding too.
    assert_eq!(summary.holding_count, 2);
    assert_eq!(summary.transaction_count, 2);
}

// ACC-020 — closed holding (qty=0) does not count as active
#[tokio::test]
async fn test_get_summary_closed_holding_not_counted_as_active() {
    let pool = setup_pool().await;
    let account_svc = make_account_service(&pool);
    let asset_svc = make_asset_service(&pool);

    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create(
            "Test Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    // Cash is now a Holding (CSH-090): seed it before any purchase so CSH-041 holds.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2020-01-01"), 1_000_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: entered("2026-01-01"),
                quantity: from_surface(1_000_000),
                unit_price: 10_000_000,
                exchange_rate: 1_000_000,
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
                asset_id: asset.id.clone(),
                date: entered("2026-01-02"),
                quantity: from_surface(1_000_000),
                unit_price: 12_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc = deletion(&pool, account_svc);
    let summary = uc.get_summary(&account.id).await.unwrap();

    // Asset holding closed (qty=0) — Cash Holding still active.
    assert_eq!(summary.holding_count, 1);
    // 3 transactions: Deposit + Purchase + Sell.
    assert_eq!(summary.transaction_count, 3);
}

// get_summary translates raw repo failure to AccountError::DatabaseError.
#[tokio::test]
async fn get_summary_translates_repo_failure_to_database_error() {
    use crate::context::account::{
        Account, MockAccountRepository, MockHoldingRepository, MockTransactionRepository,
    };

    let mut mock_ar = MockAccountRepository::new();
    mock_ar.expect_get_by_id().returning(|_| {
        Account::new("Test".into(), String::new(), "EUR".into(), false)
            .map(Some)
            .map_err(Into::into)
    });
    let mut mock_hr = MockHoldingRepository::new();
    mock_hr
        .expect_count_active_for_account()
        .returning(|_| Err(anyhow::anyhow!("simulated holding-repo failure")));
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_count_by_account()
        .returning(|_| Err(anyhow::anyhow!("simulated transaction-repo failure")));
    let svc = Arc::new(AccountService::new(
        Box::new(mock_ar),
        Box::new(mock_hr),
        Box::new(mock_tr),
    ));
    let uc = deletion(&setup_pool().await, svc);
    let err = uc.get_summary("any-id").await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}
