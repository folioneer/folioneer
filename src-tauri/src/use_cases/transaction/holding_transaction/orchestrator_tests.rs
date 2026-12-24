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

/// Seeds an account's cash through the services the use case holds.
struct CashSeed<'a>(&'a HoldingTransactionUseCase);

impl CashSeed<'_> {
    async fn record_deposit(
        &self,
        account_id: &str,
        date: jiff::civil::Date,
        amount: i64,
        note: Option<String>,
    ) -> Result<crate::context::account::Transaction, AccountError> {
        let uc = self.0;
        ensure_cash_for(&uc.account_service, &*uc.asset_service, account_id, "test").await?;
        uc.account_service
            .record_deposit(account_id, date, amount, note)
            .await
    }
}

fn cash_of(uc: &HoldingTransactionUseCase) -> CashSeed<'_> {
    CashSeed(uc)
}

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

#[tokio::test]
async fn trx_024_a_correction_from_a_surface_reads_in_the_scale_of_what_it_corrects() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    let opening = uc
        .account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            day("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            1_000_000,
        )
        .await
        .unwrap();

    assert_eq!(
        uc.stored_correction_quantity(&opening.id, "3")
            .await
            .unwrap(),
        from_surface(micro(3))
    );
    // Nothing to read the scale from: the transaction's absence is refused further on.
    assert_eq!(
        uc.stored_correction_quantity("no-such-transaction", "3")
            .await
            .unwrap(),
        from_surface(micro(3))
    );
}

// DIV-022A (#734) — a dividend whose asset and account share a currency is corrected at a rate
// of one: any other is refused, and nothing is written.
#[tokio::test]
async fn div_022a_a_correction_at_a_rate_other_than_one_within_one_currency_is_refused() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    uc.account_service
        .buy_holding(
            &account.id,
            asset.id.clone(),
            day("2024-01-15"),
            from_surface(micro(10)),
            micro(50),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    let recorded = account_svc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            day("2024-06-15"),
            micro(200),
            micro(1),
            None,
        )
        .await
        .expect("a rate of one");

    let corrected = uc
        .correct_transaction(
            &account.id,
            &recorded.id,
            recorded.date,
            micro(300),
            recorded.unit_price,
            Some(1_085_000),
            0,
            None,
            None,
        )
        .await;
    assert!(
        matches!(corrected, Err(AccountError::ExchangeRateNotOne)),
        "{corrected:?}"
    );
    let stored = account_svc
        .get_transaction_by_id(&recorded.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.total_amount, micro(200), "nothing was written");
}
