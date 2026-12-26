use super::*;
use crate::context::account::entered;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
    TransactionType,
};
use crate::context::asset::{
    AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository, SqliteAssetRepository,
};
use sqlx::sqlite::SqlitePoolOptions;

const M: i64 = 1_000_000;

/// The cash use case over a fresh database, with one account named `PEA`: its id.
async fn bench() -> (CashUseCase, String) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("test pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    let accounts = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let assets = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool)),
    ));
    let account = accounts
        .create("PEA".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .expect("account")
        .id;
    (CashUseCase::new(accounts, assets), account)
}

// CSH-022 — a deposit from the window: the typed Result end to end (no anyhow at this
// boundary).
#[tokio::test]
async fn csh_022_a_deposit_is_recorded() {
    let (cash, account) = bench().await;
    let tx = cash
        .record_deposit(&account, entered("2024-01-01"), 500 * M, None)
        .await
        .expect("deposit");
    assert_eq!(tx.transaction_type, TransactionType::Deposit);
    assert_eq!(tx.total_amount, 500 * M);
}

// CSH-032 — a withdrawal from the window takes the cash out.
#[tokio::test]
async fn csh_032_a_withdrawal_is_recorded() {
    let (cash, account) = bench().await;
    cash.record_deposit(&account, entered("2024-01-01"), 500 * M, None)
        .await
        .expect("deposit");
    let tx = cash
        .record_withdrawal(&account, entered("2024-01-02"), 200 * M, None)
        .await
        .expect("withdrawal");
    assert_eq!(tx.transaction_type, TransactionType::Withdrawal);
}
