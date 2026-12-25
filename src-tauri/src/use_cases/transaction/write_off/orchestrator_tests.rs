use super::*;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetService, SqliteAssetCategoryRepository, SqliteAssetPriceRepository, SqliteAssetRepository,
};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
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

fn make_services(pool: &sqlx::Pool<sqlx::Sqlite>) -> (Arc<AccountService>, Arc<AssetService>) {
    let account_svc = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let asset_svc = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));
    (account_svc, asset_svc)
}

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

// WOF-010 — an unknown asset is refused with an error of its own, before the account
// BC's checks.
#[tokio::test]
async fn wof_010_a_write_off_of_an_unknown_asset_is_refused() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = WriteOffUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_write_off(
            &account.id,
            "nonexistent-asset".to_string(),
            day("2024-06-15"),
            from_surface(micro(1)),
            WriteOffReason::Dust,
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, WriteOffError::UseCase(WriteOffTask::AssetNotFound)),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
}
