//! What the tests of the service's files share: a database, an account and its data.

use crate::context::account::domain::entered;
use crate::context::account::TradeOp;
use crate::context::account::{
    Account, AccountService, MockAccountRepository, SqliteAccountRepository,
    SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::shared::domain::quantity::from_surface;
use crate::shared::infrastructure::uow::UnitOfWork;
use sqlx::sqlite::SqlitePoolOptions;

#[derive(Debug, thiserror::Error)]
#[error("simulated DB failure")]
pub(super) struct SimulatedSaveError;

pub(super) async fn setup(pool: &sqlx::Pool<sqlx::Sqlite>) -> (AccountService, String) {
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    );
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
    (svc, asset_id)
}

pub(super) async fn make_pool() -> sqlx::Pool<sqlx::Sqlite> {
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

pub(super) async fn setup_service() -> AccountService {
    let pool = make_pool().await;
    AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
}

pub(super) async fn enable_management_fees(svc: &AccountService, account: &Account) -> Account {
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
pub(super) async fn seed_cash_for_account(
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

pub(super) fn micro(v: i64) -> i64 {
    v * 1_000_000
}

/// An account repository that knows every account, each under the weighted average
/// (CBM-012).
pub(super) fn known_account_repo() -> MockAccountRepository {
    let mut repo = MockAccountRepository::new();
    repo.expect_get_by_id().returning(|_| {
        Account::new("Test".to_string(), String::new(), "EUR".to_string(), false)
            .map(Some)
            .map_err(Into::into)
    });
    repo
}

/// A unit of work over an empty in-memory database, for a service whose repositories are
/// mocks.
pub(super) async fn memory_unit() -> UnitOfWork {
    use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory pool opens");
    SqliteTransactionManager::new(pool)
        .begin()
        .await
        .expect("unit begins")
}

/// An account with management fees enabled, cash, and `quantity` of the asset bought
/// on 2024-01-01.
pub(super) async fn account_holding(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    svc: &AccountService,
    asset_id: &str,
    name: &str,
    quantity: i64,
) -> Account {
    let account = svc
        .create(name.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let account = enable_management_fees(svc, &account).await;
    seed_cash_for_account(pool, svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        TradeOp {
            asset_id: asset_id.to_string(),
            date: entered("2024-01-01"),
            quantity: from_surface(quantity),
            unit_price: micro(50),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();
    account
}

/// Seeds the cash asset an account's cash holding refers to.
pub(super) async fn seed_cash_asset_row(pool: &sqlx::Pool<sqlx::Sqlite>, currency: &str) {
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, 'Cash', 'default-uncategorized', ?, 1)",
    )
    .bind(crate::core::cash::system_cash_asset_id(currency))
    .bind(format!("Cash {currency}"))
    .bind(currency)
    .bind(currency)
    .execute(pool)
    .await
    .expect("seed cash asset row");
}
