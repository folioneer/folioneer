use super::*;
use crate::context::account::entered;
use crate::context::account::EntryDate;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use crate::use_cases::transaction::trade::TradeFigures;
use crate::use_cases::transaction::trade::{OpenHoldingError, OpenHoldingTask};
use sqlx::sqlite::SqlitePoolOptions;

/// Seeds an account's cash through the services the use case holds.
struct CashSeed<'a>(&'a TradeUseCase);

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

fn cash_of(uc: &TradeUseCase) -> CashSeed<'_> {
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

// TRX-047 — happy path: transaction and holding created with correct fields
// TRX-056 — AssetNotFound when asset does not exist
#[tokio::test]
async fn open_holding_rejects_unknown_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = TradeUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            "nonexistent-asset".to_string(),
            entered("2024-01-01"),
            from_surface(micro(1)),
            micro(100),
            Some(1_000_000),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            OpenHoldingError::UseCase(OpenHoldingTask::AssetNotFound)
        ),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
}

// TRX-050 — ArchivedAsset when asset is archived
#[tokio::test]
async fn open_holding_rejects_archived_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    asset_svc.archive_asset(&asset.id).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = TradeUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            asset.id,
            entered("2024-01-01"),
            from_surface(micro(1)),
            micro(100),
            Some(1_000_000),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            OpenHoldingError::UseCase(OpenHoldingTask::ArchivedAsset)
        ),
        "expected UseCase(ArchivedAsset), got: {err:?}"
    );
}

// TRX-028 / SEL-037 — a purchase on an archived asset is saved and the asset stays
// archived; a sale of it is refused until it is unarchived, and then goes through.
#[tokio::test]
async fn an_archived_asset_is_bought_and_stays_archived_and_is_not_sold() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = TradeUseCase::new(account_svc.clone(), asset_svc.clone());
    uc.ensure_cash_for(&account.id, "test").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), micro(10_000), None)
        .await
        .unwrap();
    asset_svc.archive_asset(&asset.id).await.unwrap();

    let bought = uc
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: entered("2024-01-02"),
                quantity: from_surface(micro(10)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("a purchase on an archived asset is saved");
    assert_eq!(
        bought.quantity,
        crate::shared::domain::quantity::from_surface(micro(10))
    );
    let still = asset_svc.get_asset_by_id(&asset.id).await.unwrap().unwrap();
    assert!(still.is_archived, "the purchase unarchives nothing");

    let refused = uc
        .sell_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: entered("2024-01-03"),
                quantity: from_surface(micro(1)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap_err();
    assert!(
        matches!(refused, AccountError::ArchivedAssetSell),
        "expected ArchivedAssetSell, got: {refused:?}"
    );

    asset_svc.unarchive_asset(&asset.id).await.unwrap();
    uc.sell_holding(
        &account.id,
        TradeFigures {
            asset_id: asset.id.clone(),
            date: entered("2024-01-03"),
            quantity: from_surface(micro(1)),
            unit_price: micro(100),
            exchange_rate: Some(micro(1)),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .expect("sold once unarchived");
}

// CSH-061 — open_holding rejects an OpeningBalance against a Cash Asset
// (user must record initial cash via record_deposit instead).
#[tokio::test]
async fn open_holding_rejects_cash_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = TradeUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            cash_asset.id,
            entered("2024-01-01"),
            micro(1),
            micro(100),
            Some(1_000_000),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            OpenHoldingError::UseCase(OpenHoldingTask::OpeningBalanceOnCashAsset)
        ),
        "expected UseCase(OpeningBalanceOnCashAsset), got: {err:?}"
    );
}

// TRX-047 — happy path: transaction and holding created with correct fields
#[tokio::test]
async fn open_holding_happy_path() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = TradeUseCase::new(account_svc.clone(), asset_svc);
    let tx = uc
        .open_holding(
            &account.id,
            asset.id.clone(),
            entered("2024-01-01"),
            from_surface(micro(2)),
            micro(200),
            Some(1_000_000),
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::OpeningBalance);
    assert_eq!(tx.total_amount, micro(200));
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.exchange_rate, 1_000_000);
    assert_eq!(tx.unit_price, micro(100));

    let holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    assert_eq!(holdings.len(), 1);
    assert_eq!(
        holdings[0].quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(holdings[0].average_price, micro(100));
}

// TRX-027 — buy_holding happy path through the orchestrator: typed Result
// flows from AccountService through the orchestrator unchanged.
#[tokio::test]
async fn buy_holding_orchestrator_happy_path() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = TradeUseCase::new(account_svc.clone(), asset_svc);
    // Seed cash through the orchestrator so ensure_cash_for has been exercised
    // before the buy.
    cash_of(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(10_000), None)
        .await
        .unwrap();

    let tx = uc
        .buy_holding(
            &account.id,
            TradeFigures {
                asset_id: asset.id.clone(),
                date: entered("2024-01-15"),
                quantity: from_surface(micro(2)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::Purchase);
    assert_eq!(tx.total_amount, micro(200));
}

// When `buy_holding` is called for a nonexistent account, the
// orchestrator's `ensure_cash_for` surfaces it as the typed
// `Application(AccountNotFound { account_id })` — same shape every other
// path raises for the same condition.
#[tokio::test]
async fn buy_holding_orchestrator_unknown_account_returns_application() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let uc = TradeUseCase::new(account_svc, asset_svc);

    let err = uc
        .buy_holding(
            "nonexistent-account-id",
            TradeFigures {
                asset_id: "irrelevant-asset".to_string(),
                date: entered("2024-01-15"),
                quantity: from_surface(micro(1)),
                unit_price: micro(100),
                exchange_rate: Some(micro(1)),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap_err();

    match err {
        AccountError::AccountNotFound { account_id } => {
            assert_eq!(account_id, "nonexistent-account-id");
        }
        other => panic!("expected AccountNotFound, got: {other:?}"),
    }
}
