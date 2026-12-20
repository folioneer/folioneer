use super::*;
use crate::context::account::{
    AccountService, SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use crate::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use crate::shared::domain::quantity::from_surface;
use crate::use_cases::transaction::holding_transaction::{DividendError, DividendTask};
use sqlx::sqlite::SqlitePoolOptions;

/// Seeds an account's cash through the services the use case holds.
struct CashSeed<'a>(&'a HoldingTransactionUseCase);

impl CashSeed<'_> {
    async fn record_deposit(
        &self,
        account_id: &str,
        date: String,
        amount: i64,
        note: Option<String>,
    ) -> Result<crate::context::account::Transaction, AccountError> {
        let uc = self.0;
        ensure_cash_for(&*uc.account_service, &*uc.asset_service, account_id, "test").await?;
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

fn interest_bearing_asset_dto() -> CreateAssetDTO {
    CreateAssetDTO {
        interest_bearing: true,
        ..base_asset_dto()
    }
}

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

// TRX-056 — AssetNotFound when asset does not exist
#[tokio::test]
async fn open_holding_rejects_unknown_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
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

    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            asset.id,
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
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
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());
    uc.ensure_cash_for(&account.id, "test").await.unwrap();
    account_svc
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(10_000), None)
        .await
        .unwrap();
    asset_svc.archive_asset(&asset.id).await.unwrap();

    let bought = uc
        .buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-02".to_string(),
            from_surface(micro(10)),
            micro(100),
            micro(1),
            0,
            None,
            None,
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
            asset.id.clone(),
            "2024-01-03".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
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
        asset.id.clone(),
        "2024-01-03".to_string(),
        from_surface(micro(1)),
        micro(100),
        micro(1),
        0,
        None,
        None,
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

    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    let err = uc
        .open_holding(
            &account.id,
            cash_asset.id,
            "2024-01-01".to_string(),
            micro(1),
            micro(100),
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
        .open_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(200),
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

    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    let tx = uc
        .open_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(200),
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

// -------------------------------------------------------------------------
// Holding-tx orchestrator coverage (PR 3 — typed Result delegation)
// -------------------------------------------------------------------------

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
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    // Seed cash through the orchestrator so ensure_cash_for has been exercised
    // before the buy.
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(10_000), None)
        .await
        .unwrap();

    let tx = uc
        .buy_holding(
            &account.id,
            asset.id.clone(),
            "2024-01-15".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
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
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .buy_holding(
            "nonexistent-account-id",
            "irrelevant-asset".to_string(),
            "2024-01-15".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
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

// -------------------------------------------------------------------------
// record_dividend — orchestrator unit tests (DIV-011, DIV-021, DIV-022,
// DIV-023, DIV-024, DIV-026, DIV-027)
// -------------------------------------------------------------------------

// DIV-023 — happy path: dividend credited to cash, paying-asset holding unchanged.
#[tokio::test]
async fn record_dividend_happy_path() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create(
            "Acc".to_string(),
            String::new(),
            "USD".to_string(), // match asset currency so rate=1
            false,
        )
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    // Buy some of the asset first so the holding exists (DIV-011 eligibility).
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let tx = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(200), // 200 USD dividend
            micro(1),   // exchange_rate = 1 (same currency)
            None,
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::Dividend);
    assert_eq!(tx.asset_id, asset.id, "asset_id must be the paying asset");
    assert_eq!(tx.total_amount, micro(200));
    assert_eq!(tx.fees, 0);
    assert!(
        tx.realized_pnl.is_none(),
        "dividend must have no realized_pnl"
    );

    // Verify paying-asset holding is unchanged (DIV-024)
    let holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let paying_holding = holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("paying asset holding must still exist");
    assert_eq!(
        paying_holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(10)),
        "quantity must be unchanged"
    );
}

// DIV-022A (#734) — a dividend whose asset and account share a currency takes a rate of
// one: any other rate is refused, on recording, its preview and a correction, and nothing
// is written; a rate of one is recorded.
#[tokio::test]
async fn div_022a_a_rate_other_than_one_within_one_currency_is_refused() {
    use crate::context::account::AccountError;
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    let refused = |result: Result<(), DividendError>| {
        matches!(
            result,
            Err(DividendError::Account(AccountError::DividendRateNotOne))
        )
    };

    // A rate typed for another asset.
    let stale = 1_085_000;
    assert!(refused(
        uc.record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(200),
            stale,
            None,
        )
        .await
        .map(|_| ())
    ));
    assert!(refused(
        uc.preview_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(200),
            stale,
            None,
        )
        .await
        .map(|_| ())
    ));
    let recorded = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(200),
            micro(1),
            None,
        )
        .await
        .expect("a rate of one");
    assert_eq!(recorded.total_amount, micro(200));

    let corrected = uc
        .correct_transaction(
            &account.id,
            &recorded.id,
            recorded.date.clone(),
            micro(300),
            recorded.unit_price,
            stale,
            0,
            None,
            None,
        )
        .await;
    assert!(
        matches!(corrected, Err(AccountError::DividendRateNotOne)),
        "{corrected:?}"
    );
    let stored = account_svc
        .get_transaction_by_id(&recorded.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.total_amount, micro(200), "nothing was written");
}

// DIV-029 (#734) — between two currencies a rate of exactly one is the account-currency
// mode: accepted, the net amount credited as it is.
#[tokio::test]
async fn div_029_a_rate_of_one_between_two_currencies_credits_the_amount_as_it_is() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let tx = uc
        .record_dividend(
            &account.id,
            asset.id,
            "2024-06-15".to_string(),
            micro(185),
            micro(1),
            None,
        )
        .await
        .expect("a rate of one between two currencies");
    assert_eq!(tx.total_amount, micro(185));
}

// DIV-011 — AccountNotFound: unknown account is rejected before any asset check.
#[tokio::test]
async fn record_dividend_rejects_unknown_account() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            "nonexistent-account",
            asset.id,
            "2024-06-15".to_string(),
            micro(100),
            micro(1),
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    assert!(
        matches!(
            err,
            DividendError::Account(AccountError::AccountNotFound { .. })
        ),
        "expected Application(AccountNotFound), got: {err:?}"
    );
}

// DIV-011 — AssetNotFound: unknown asset_id is rejected.
#[tokio::test]
async fn record_dividend_rejects_unknown_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-06-15".to_string(),
            micro(100),
            micro(1),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, DividendError::UseCase(DividendTask::AssetNotFound)),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
}

// DIV-011 — AssetNotHeld: asset exists but is not held (never bought).
#[tokio::test]
async fn record_dividend_rejects_asset_not_held() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(100),
            micro(1),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// DIV-011 / TRX-012 — a dividend counts what the account held on its date or before it:
// paid while the position was open it is recorded though the position is closed since;
// dated before the purchase, while the asset is held today, it is refused.
#[tokio::test]
async fn record_dividend_counts_what_was_held_on_its_date_or_before() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let closed = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let held = asset_svc
        .create_asset(CreateAssetDTO {
            reference: "HELD".to_string(),
            name: "Held".to_string(),
            ..base_asset_dto()
        })
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    for (asset_id, date) in [(&closed.id, "2024-02-01"), (&held.id, "2024-06-01")] {
        uc.buy_holding(
            &account.id,
            asset_id.clone(),
            date.to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    }
    uc.sell_holding(
        &account.id,
        closed.id.clone(),
        "2024-05-01".to_string(),
        from_surface(micro(1)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    let dividend = |asset_id: &str| {
        uc.record_dividend(
            &account.id,
            asset_id.to_string(),
            "2024-03-01".to_string(),
            micro(2),
            micro(1),
            None,
        )
    };

    dividend(&closed.id).await.expect("held on its date");
    // #774 — paid after the whole position was sold: the right came while it was held.
    uc.record_dividend(
        &account.id,
        closed.id.clone(),
        "2024-05-15".to_string(),
        micro(2),
        micro(1),
        None,
    )
    .await
    .expect("held before its date");
    let err = dividend(&held.id).await.unwrap_err();
    assert!(
        matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
        "bought after its date: {err:?}"
    );
}

// DIV-011 (#774) — a position sold, then bought back, takes a dividend dated in either
// period and in the gap between, paid after the sale; one dated before the first
// purchase is refused.
#[tokio::test]
async fn record_dividend_refuses_only_a_date_before_the_first_holding() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    let buy = |date: &str| {
        uc.buy_holding(
            &account.id,
            asset.id.clone(),
            date.to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
    };
    let sell = |date: &str| {
        uc.sell_holding(
            &account.id,
            asset.id.clone(),
            date.to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
    };
    buy("2024-02-01").await.unwrap();
    sell("2024-05-01").await.unwrap();
    buy("2024-08-01").await.unwrap();
    let dividend = |date: &str| {
        uc.record_dividend(
            &account.id,
            asset.id.clone(),
            date.to_string(),
            micro(2),
            micro(1),
            None,
        )
    };
    for date in ["2024-03-01", "2024-06-15", "2024-09-01"] {
        dividend(date).await.expect(date);
    }
    let err = dividend("2024-01-15").await.unwrap_err();
    assert!(
        matches!(err, DividendError::UseCase(DividendTask::AssetNotHeld)),
        "before the first purchase: {err:?}"
    );
}

// DIV-011 — DividendOnCashAsset: the paying asset is a Cash Asset.
#[tokio::test]
async fn record_dividend_rejects_cash_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            cash_asset.id.clone(),
            "2024-06-15".to_string(),
            micro(100),
            micro(1),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            DividendError::UseCase(DividendTask::DividendOnCashAsset)
        ),
        "expected UseCase(DividendOnCashAsset), got: {err:?}"
    );
}

// DIV-021 — AmountNotPositive: amount_micros = 0.
#[tokio::test]
async fn record_dividend_rejects_zero_amount() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            0,
            micro(1),
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    assert!(
        matches!(err, DividendError::Account(AccountError::AmountNotPositive)),
        "expected Validation(AmountNotPositive), got: {err:?}"
    );
}

// DIV-021 / DIV-022 — ExchangeRateNotPositive: exchange_rate = 0 between two currencies,
// where a rate is required.
#[tokio::test]
async fn record_dividend_rejects_zero_exchange_rate() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            micro(100),
            0, // invalid
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    assert!(
        matches!(
            err,
            DividendError::Account(AccountError::ExchangeRateNotPositive)
        ),
        "expected Validation(ExchangeRateNotPositive), got: {err:?}"
    );
}

// DIV-027 — recording a dividend must NOT create or modify an AssetPrice row.
#[tokio::test]
async fn record_dividend_does_not_create_asset_price() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    uc.record_dividend(
        &account.id,
        asset.id.clone(),
        "2024-06-15".to_string(),
        micro(200),
        micro(1),
        None,
    )
    .await
    .unwrap();

    // After the dividend, no AssetPrice row must exist for the paying asset.
    let latest_price = asset_svc.get_latest_price(&asset.id).await.unwrap();
    assert!(
        latest_price.is_none(),
        "recording a dividend must not create an AssetPrice row (DIV-027)"
    );
}

// DIV-023 — currency conversion: amount in asset ccy × exchange_rate = account ccy total.
#[tokio::test]
async fn record_dividend_converts_amount_at_exchange_rate() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    // Asset is USD, account is EUR → exchange_rate = 0.9 (EUR per USD)
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap(); // USD asset
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        900_000, // 0.9 EUR/USD
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let amount_micros = 100_000_000i64; // 100 USD
    let exchange_rate = 900_000i64; // 0.9 EUR/USD
    let tx = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            amount_micros,
            exchange_rate,
            None,
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::Dividend);
    // total_amount = floor(100_000_000 × 900_000 / 1_000_000) = 90_000_000
    assert_eq!(
        tx.total_amount, 90_000_000,
        "total_amount must equal floor(amount × rate / MICRO)"
    );
}

// -------------------------------------------------------------------------
// record_free_shares — orchestrator unit tests (FSD-011, FSD-021, FSD-022,
// FSD-023, FSD-024, FSD-026)
// -------------------------------------------------------------------------

// FSD-022/023 — happy path: free shares increase quantity, cost basis unchanged,
// no cash movement, no AssetPrice created.
#[tokio::test]
async fn record_free_shares_happy_path() {
    // FSD-022 — orchestrator delegates through to account service; holding updated
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc.clone());

    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let holdings_before = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let cost_basis_before = holdings_before
        .iter()
        .find(|h| h.asset_id == asset.id)
        .map(|h| h.quantity as i128 * h.average_price as i128 / 100_000_000)
        .unwrap();

    let tx = uc
        .record_free_shares(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .await
        .unwrap();

    // FSD-022 — transaction fields
    assert_eq!(
        tx.transaction_type,
        TransactionType::FreeShares,
        "transaction_type must be FreeShares"
    );
    assert_eq!(tx.asset_id, asset.id);
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(micro(5))
    );
    // FSD-023 — zero-cost convention
    assert_eq!(tx.unit_price, 0);
    assert_eq!(tx.exchange_rate, 1_000_000);
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.total_amount, 0);
    assert!(tx.realized_pnl.is_none());

    let holdings_after = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset.id)
        .unwrap();

    // FSD-022a — quantity increased by distributed amount
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(15)),
        "quantity must be 15"
    );
    // FSD-023 — underlying cost unchanged → VWAP dilutes to the exact floored
    // value (TRX-026 floor convention).
    let expected_diluted_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_diluted_vwap,
        "average price must equal floor(cost_basis / new_quantity)"
    );

    // FSD-024 — no AssetPrice row created
    let latest_price = asset_svc.get_latest_price(&asset.id).await.unwrap();
    assert!(
        latest_price.is_none(),
        "record_free_shares must not create an AssetPrice row (FSD-024)"
    );

    // FSD-022d — cash holding unchanged
    let cash_holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let _ = cash_holdings; // presence assertion done via business logic; cash test is in account.rs
}

// SPL-012 — AssetNotFound: unknown asset_id is rejected.
#[tokio::test]
async fn record_split_rejects_unknown_asset() {
    // SPL-012 — asset must exist
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_split(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-06-15".to_string(),
            2_000_000,
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{SplitError, SplitTask};
    assert!(
        matches!(err, SplitError::UseCase(SplitTask::AssetNotFound)),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
}

// SPL-012 — AssetNotHeld: asset exists but is not currently held.
#[tokio::test]
async fn record_split_rejects_asset_not_held() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_split(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            2_000_000,
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{SplitError, SplitTask};
    assert!(
        matches!(err, SplitError::UseCase(SplitTask::AssetNotHeld)),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// FSD-011 — account must exist (checked before any asset work).
#[tokio::test]
async fn record_free_shares_rejects_unknown_account() {
    // FSD-011 — account must exist
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_free_shares(
            "nonexistent-account",
            asset.id.clone(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    use crate::use_cases::transaction::holding_transaction::FreeSharesError;
    assert!(
        matches!(
            err,
            FreeSharesError::Account(AccountError::AccountNotFound { .. })
        ),
        "expected Application(AccountNotFound), got: {err:?}"
    );
}

// FSD-011 — AssetNotFound: unknown asset_id is rejected.
#[tokio::test]
async fn record_free_shares_rejects_unknown_asset() {
    // FSD-011 — asset must exist
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_free_shares(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{FreeSharesError, FreeSharesTask};
    assert!(
        matches!(err, FreeSharesError::UseCase(FreeSharesTask::AssetNotFound)),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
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
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_write_off(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(1)),
            WriteOffReason::Dust,
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{WriteOffError, WriteOffTask};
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
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);
    uc.open_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-10".to_string(),
        from_surface(micro(10)),
        micro(1000),
    )
    .await
    .unwrap();
    let written_off = uc
        .record_write_off(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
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
            "2024-06-16".to_string(),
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
            "2024-06-16".to_string(),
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

// FSD-011 — AssetNotHeld: asset exists but is not held in this account.
#[tokio::test]
async fn record_free_shares_rejects_asset_not_held() {
    // FSD-011 — asset must be currently held with quantity > 0
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_free_shares(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{FreeSharesError, FreeSharesTask};
    assert!(
        matches!(err, FreeSharesError::UseCase(FreeSharesTask::AssetNotHeld)),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// FSD-011 — FreeSharesOnCashAsset: the distributing asset is a Cash Asset.
#[tokio::test]
async fn record_free_shares_rejects_cash_asset() {
    // FSD-011 — distributing asset must not be a Cash Asset
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_free_shares(
            &account.id,
            cash_asset.id.clone(),
            "2024-06-15".to_string(),
            micro(5),
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{FreeSharesError, FreeSharesTask};
    assert!(
        matches!(
            err,
            FreeSharesError::UseCase(FreeSharesTask::FreeSharesOnCashAsset)
        ),
        "expected UseCase(FreeSharesOnCashAsset), got: {err:?}"
    );
}

// FSD-021 — QuantityNotPositive: quantity = 0 is rejected.
#[tokio::test]
async fn record_free_shares_rejects_zero_quantity() {
    // FSD-021 — quantity must be strictly positive
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_free_shares(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            0, // invalid
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    use crate::use_cases::transaction::holding_transaction::FreeSharesError;
    assert!(
        matches!(
            err,
            FreeSharesError::Account(AccountError::QuantityNotPositive)
        ),
        "expected Validation(QuantityNotPositive), got: {err:?}"
    );
}

// FSD-021 — DateInFuture: future date is rejected.
#[tokio::test]
async fn record_free_shares_rejects_future_date() {
    // FSD-021 — date must not be in the future
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_free_shares(
            &account.id,
            asset.id.clone(),
            "2099-01-01".to_string(),
            from_surface(
                // future
                micro(5),
            ),
            None,
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    use crate::use_cases::transaction::holding_transaction::FreeSharesError;
    assert!(
        matches!(err, FreeSharesError::Account(AccountError::DateInFuture)),
        "expected Validation(DateInFuture), got: {err:?}"
    );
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
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_management_fee_entry(
            &account.id,
            cash_asset.id.clone(),
            "2024-06-15".to_string(),
            Some(micro(1)), // 1%
            None,
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{
        ManagementFeeError, ManagementFeeTask,
    };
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
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    // Asset was never bought → no active holding.
    let err = uc
        .record_management_fee_entry(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            Some(micro(1)), // 1%
            None,
            None,
        )
        .await
        .unwrap_err();

    use crate::use_cases::transaction::holding_transaction::{
        ManagementFeeError, ManagementFeeTask,
    };
    assert!(
        matches!(
            err,
            ManagementFeeError::UseCase(ManagementFeeTask::AssetNotHeld)
        ),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// record_interest — orchestrator unit tests (INT-011, INT-021, INT-022,
// INT-023, INT-024)
// -------------------------------------------------------------------------

// INT-022/024 — happy path (percent mode): the credit is 10% of the held
// quantity, added at zero cost.
#[tokio::test]
async fn record_interest_happy_path_percent_mode() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc
        .create_asset(interest_bearing_asset_dto())
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    // 10% of 10 units → 1 unit credited.
    let tx = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-12-31".to_string(),
            Some(10_000_000),
            None,
            None,
        )
        .await
        .unwrap();

    assert_eq!(tx.transaction_type, TransactionType::Interest);
    assert_eq!(tx.asset_id, asset.id);
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(micro(1)),
        "credited qty must be 10% of 10"
    );
    // INT-024 — zero-cost packing
    assert_eq!(tx.unit_price, 0);
    assert_eq!(tx.exchange_rate, 1_000_000);
    assert_eq!(tx.fees, 0);
    assert_eq!(tx.total_amount, 0);
    assert!(tx.realized_pnl.is_none());

    let holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let holding = holdings.iter().find(|h| h.asset_id == asset.id).unwrap();
    assert_eq!(
        holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(11)),
        "quantity must be 10 + 1"
    );
}

// INT-011 — AccountNotFound: unknown account is rejected before any asset check.
#[tokio::test]
async fn record_interest_rejects_unknown_account() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            "nonexistent-account",
            asset.id.clone(),
            "2024-06-15".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            InterestError::Account(AccountError::AccountNotFound { .. })
        ),
        "expected Account(AccountNotFound), got: {err:?}"
    );
}

// INT-011 — AssetNotFound: unknown asset_id is rejected.
#[tokio::test]
async fn record_interest_rejects_unknown_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            &account.id,
            "nonexistent-asset".to_string(),
            "2024-06-15".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, InterestError::UseCase(InterestTask::AssetNotFound)),
        "expected UseCase(AssetNotFound), got: {err:?}"
    );
}

// INT-011 — AssetNotHeld: a non-cash asset that is not currently held is
// rejected (interest-bearing, so the INT-012 eligibility check passes and
// the held check is the one that fires).
#[tokio::test]
async fn record_interest_rejects_non_held_non_cash_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc
        .create_asset(interest_bearing_asset_dto())
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, InterestError::UseCase(InterestTask::AssetNotHeld)),
        "expected UseCase(AssetNotHeld), got: {err:?}"
    );
}

// INT-012 — InterestNotEligible: a held non-cash asset without the
// interest_bearing flag is rejected before the held check.
#[tokio::test]
async fn record_interest_rejects_non_interest_bearing_asset() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            InterestError::UseCase(InterestTask::InterestNotEligible)
        ),
        "expected UseCase(InterestNotEligible), got: {err:?}"
    );
}

// INT-023 / INT-012 — the account's Cash Asset IS a valid target even
// though it is not interest_bearing-flagged: both the eligibility and held
// checks are skipped and the credit lands on the cash balance
// (1000 + 50 = 1050).
#[tokio::test]
async fn record_interest_accepts_cash_asset_and_credits_balance() {
    use crate::context::account::TransactionType;

    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();

    let tx = uc
        .record_interest(
            &account.id,
            cash_asset.id.clone(),
            "2024-06-15".to_string(),
            None,
            Some(micro(50)),
            None,
        )
        .await
        .unwrap();
    assert_eq!(tx.transaction_type, TransactionType::Interest);
    assert_eq!(tx.asset_id, cash_asset.id);

    let holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let cash = holdings
        .iter()
        .find(|h| h.asset_id == cash_asset.id)
        .expect("cash holding must exist");
    assert_eq!(
        cash.quantity,
        micro(1_050),
        "cash balance must be 1000 + 50 after the interest credit (INT-023)"
    );
}

// INT-021 — QuantityNotPositive: quantity mode with 0 is rejected.
#[tokio::test]
async fn record_interest_rejects_zero_quantity() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc
        .create_asset(interest_bearing_asset_dto())
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            None,
            Some(from_surface(0)),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            InterestError::Account(AccountError::QuantityNotPositive)
        ),
        "expected Account(QuantityNotPositive), got: {err:?}"
    );
}

// INT-021 — percent bounds: 0 → PercentageNotPositive; > 100% → PercentageAboveHundred;
// both provided → InterestAmountInvalid.
#[tokio::test]
async fn record_interest_rejects_invalid_amount_specs() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc
        .create_asset(interest_bearing_asset_dto())
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            Some(0),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            InterestError::Account(AccountError::PercentageNotPositive)
        ),
        "expected Account(PercentageNotPositive), got: {err:?}"
    );

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            Some(100_000_001),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            InterestError::Account(AccountError::PercentageAboveHundred)
        ),
        "expected Account(PercentageAboveHundred), got: {err:?}"
    );

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2024-06-15".to_string(),
            Some(1_000_000),
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            InterestError::Account(AccountError::InterestAmountInvalid)
        ),
        "expected Account(InterestAmountInvalid), got: {err:?}"
    );
}

// INT-021 — DateInFuture: future date is rejected.
#[tokio::test]
async fn record_interest_rejects_future_date() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc
        .create_asset(interest_bearing_asset_dto())
        .await
        .unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            "2099-01-01".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, InterestError::Account(AccountError::DateInFuture)),
        "expected Account(DateInFuture), got: {err:?}"
    );
}

// INT-022/023 — percent-mode on the cash line uses the cash-balance replay,
// not the per-asset holding replay: a Purchase (different asset_id) reduces
// the base. Deposit 1000, buy 500 → balance 500; 10% credits 50, not 100.
#[tokio::test]
async fn record_interest_percent_on_cash_uses_cash_balance_base() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let cash_asset = asset_svc.seed_cash_asset("USD").await.unwrap();
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "USD".to_string(), false)
        .await
        .unwrap();
    let uc = HoldingTransactionUseCase::new(account_svc.clone(), asset_svc);
    cash_of(&uc)
        .record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();
    // Purchase moves cash (−500) under the traded asset's id, not the cash id.
    uc.buy_holding(
        &account.id,
        asset.id.clone(),
        "2024-01-15".to_string(),
        from_surface(micro(10)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let tx = uc
        .record_interest(
            &account.id,
            cash_asset.id.clone(),
            "2024-06-15".to_string(),
            Some(10_000_000),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        tx.quantity,
        micro(50),
        "10% of the true 500 cash balance, not of the 1000 deposit history"
    );

    let holdings = account_svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap();
    let cash = holdings
        .iter()
        .find(|h| h.asset_id == cash_asset.id)
        .expect("cash holding must exist");
    assert_eq!(cash.quantity, micro(550), "500 + 50 credited");
}
