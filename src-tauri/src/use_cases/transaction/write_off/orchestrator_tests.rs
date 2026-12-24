use super::*;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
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

// WOF-030 / WOF-056 — the window corrects a write-off's quantity and reason through
// the use case, the holding replayed.
#[tokio::test]
async fn wof_056_a_write_off_is_corrected_with_its_reason() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = WriteOffUseCase::new(account_svc, asset_svc);
    uc.account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            day("2024-01-10"),
            from_surface(micro(10)),
            micro(1000),
            1_000_000,
        )
        .await
        .unwrap();
    let written_off = uc
        .record_write_off(
            &account.id,
            asset.id.clone(),
            day("2024-06-15"),
            from_surface(micro(1)),
            WriteOffReason::Dust,
            None,
        )
        .await
        .unwrap();

    let corrected = uc
        .correct_write_off(
            &account.id,
            &written_off.id,
            day("2024-06-16"),
            from_surface(micro(2)),
            WriteOffReason::Lost,
            Some("seed lost".to_string()),
        )
        .await
        .unwrap();

    assert_eq!(corrected.id, written_off.id);
    assert_eq!(
        corrected.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(corrected.write_off_reason, Some(WriteOffReason::Lost));
    assert_eq!(corrected.realized_pnl, Some(-micro(200)));
    let refused = uc
        .correct_write_off(
            &account.id,
            &written_off.id,
            day("2024-06-16"),
            from_surface(micro(11)),
            WriteOffReason::Lost,
            None,
        )
        .await
        .unwrap_err();
    // WOF-030 — refused as recording refuses, naming what was held then (#607).
    assert!(
        matches!(
            refused,
            AccountError::Oversell {
                available: 1_000_000_000,
                requested: 1_100_000_000
            }
        ),
        "expected Oversell of the 10 held, got: {refused:?}"
    );
}
