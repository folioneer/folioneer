use super::*;
use crate::context::account::entered;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetService, CreateAssetDTO, SqliteAssetCategoryRepository, SqliteAssetPriceRepository,
    SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::use_cases::transaction::management_fee::{ManagementFeeError, ManagementFeeTask};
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

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

// FEE-012 — ManagementFeeOnCashAsset: the charged asset must not be a Cash Asset.
#[tokio::test]
async fn fee_012_record_management_fee_rejects_cash_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = ManagementFeeUseCase::new(
        account_svc,
        asset_svc,
        crate::shared::infrastructure::container::AppContainer::build(
            pool.clone(),
            None,
            None,
            None,
        )
        .fee_schedules,
    );

    let err = uc
        .record_management_fee_entry(
            &account.id,
            cash_asset.id.clone(),
            entered("2024-06-15"),
            Some(micro(1)), // 1%
            None,
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            ManagementFeeError::UseCase(ManagementFeeTask::ManagementFeeOnCashAsset)
        ),
        "expected UseCase(ManagementFeeOnCashAsset), got: {err:?}"
    );
}

// FEE-012 — AssetNotHeld: the asset exists and is non-cash but is not currently held.
#[tokio::test]
async fn fee_012_record_management_fee_rejects_asset_not_held() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = ManagementFeeUseCase::new(
        account_svc,
        asset_svc,
        crate::shared::infrastructure::container::AppContainer::build(
            pool.clone(),
            None,
            None,
            None,
        )
        .fee_schedules,
    );

    // Asset was never bought → no active holding.
    let err = uc
        .record_management_fee_entry(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            Some(micro(1)), // 1%
            None,
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            ManagementFeeError::UseCase(ManagementFeeTask::AssetNotHeld)
        ),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}
