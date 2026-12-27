use super::*;
use crate::context::account::entered;
use crate::context::account::EntryDate;
use crate::context::account::TradeOp;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::account::{PaidIn, PaymentTerms};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use sqlx::sqlite::SqlitePoolOptions;

/// Seeds an account's cash through the services the use case holds.
struct CashSeed<'a>(&'a CorrectionUseCase);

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
            .record_deposit(account_id, EntryDate::on_the_day(date), amount, note)
            .await
    }
}

fn cash_of(uc: &CorrectionUseCase) -> CashSeed<'_> {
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
    let uc = CorrectionUseCase::new(account_svc.clone(), asset_svc);
    let opening = uc
        .account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            entered("2024-01-01"),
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
    let uc = CorrectionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    uc.account_service
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: entered("2024-01-15"),
                quantity: from_surface(micro(10)),
                unit_price: micro(50),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let recorded = account_svc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            PaymentTerms::new(
                entered("2024-06-15"),
                micro(200),
                PaidIn::new("USD", micro(1)),
                None,
            ),
        )
        .await
        .expect("a rate of one");

    let corrected = uc
        .correct_transaction(
            &account.id,
            &recorded.id,
            CorrectionFields {
                date: EntryDate::on_the_day(recorded.date),
                quantity: micro(300),
                unit_price: recorded.unit_price,
                currency: None,
                exchange_rate: Some(1_085_000),
                fees: 0,
                total: None,
                note: None,
            },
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
    let uc = CorrectionUseCase::new(account_svc, asset_svc);
    uc.account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            entered("2024-01-10"),
            from_surface(micro(10)),
            micro(1000),
            1_000_000,
        )
        .await
        .unwrap();
    let written_off = uc
        .account_service
        .record_write_off(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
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
            entered("2024-06-16"),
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
            entered("2024-06-16"),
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
