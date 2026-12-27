use super::*;
use crate::context::account::EntryDate;
use crate::context::account::TradeOp;
use crate::context::account::{entered, entered_the_day_before};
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

/// What the tests record through the services the use case holds: cash and trades.
struct Seed<'a>(&'a IncomeUseCase);

impl Seed<'_> {
    async fn record_deposit(
        &self,
        account_id: &str,
        date: jiff::civil::Date,
        amount: i64,
        note: Option<String>,
    ) -> Result<Transaction, AccountError> {
        let uc = self.0;
        ensure_cash_for(&uc.account_service, &*uc.asset_service, account_id, "test").await?;
        uc.account_service
            .record_deposit(account_id, EntryDate::on_the_day(date), amount, note)
            .await
    }
}

fn seed(uc: &IncomeUseCase) -> Seed<'_> {
    Seed(uc)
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    // Buy some of the asset first so the holding exists (DIV-011 eligibility).
    seed(&uc)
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

    let tx = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(
                micro(200),
                None, // 200 USD dividend
                None,
            ), // the rate is 1 (same currency)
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
// one: any other rate is refused, on recording and on its preview; a rate of one is recorded.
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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
    let refused = |result: Result<(), DividendError>| {
        matches!(
            result,
            Err(DividendError::Account(AccountError::ExchangeRateNotOne))
        )
    };

    // A rate typed for another asset.
    let stale = 1_085_000;
    assert!(refused(
        uc.record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(200), None, Some(stale)),
            None,
        )
        .await
        .map(|_| ())
    ));
    assert!(refused(
        uc.preview_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(200), None, Some(stale)),
            None,
        )
        .await
        .map(|_| ())
    ));
    let recorded = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(200), None, Some(micro(1))),
            None,
        )
        .await
        .expect("a rate of one");
    assert_eq!(recorded.total_amount, micro(200));
}

// DIV-029 / DIV-030 — between two currencies a rate of exactly one is a rate like another: the
// net amount is credited as it is, and stays in the asset's currency.
#[tokio::test]
async fn div_029_a_rate_of_one_between_two_currencies_credits_the_amount_as_it_is() {
    let pool = setup_pool().await;
    let (account_svc, asset_svc) = make_services(&pool);
    let asset = asset_svc.create_asset(base_asset_dto()).await.unwrap();
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let tx = uc
        .record_dividend(
            &account.id,
            asset.id,
            entered("2024-06-15"),
            AmountPaid::new(micro(185), Some("USD".to_string()), Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            "nonexistent-account",
            asset.id,
            entered("2024-06-15"),
            AmountPaid::new(micro(100), None, Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            "nonexistent-asset".to_string(),
            entered("2024-06-15"),
            AmountPaid::new(micro(100), None, Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(100), Some("USD".to_string()), Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);
    seed(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    for (asset_id, date) in [(&closed.id, "2024-02-01"), (&held.id, "2024-06-01")] {
        uc.account_service
            .buy_holding(
                &account.id,
                TradeOp {
                    asset_id: asset_id.clone(),
                    date: entered(date),
                    quantity: from_surface(micro(1)),
                    unit_price: micro(100),
                    exchange_rate: micro(1),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .unwrap();
    }
    uc.account_service
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: closed.id.clone(),
                date: entered("2024-05-01"),
                quantity: from_surface(micro(1)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let dividend = |asset_id: &str| {
        uc.record_dividend(
            &account.id,
            asset_id.to_string(),
            entered("2024-03-01"),
            AmountPaid::new(micro(2), Some("USD".to_string()), Some(micro(1))),
            None,
        )
    };

    dividend(&closed.id).await.expect("held on its date");
    // #774 — paid after the whole position was sold: the right came while it was held.
    uc.record_dividend(
        &account.id,
        closed.id.clone(),
        entered("2024-05-15"),
        AmountPaid::new(micro(2), Some("USD".to_string()), Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);
    seed(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    let buy = |date: &str| {
        uc.account_service.buy_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: entered(date),
                quantity: from_surface(micro(1)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
    };
    let sell = |date: &str| {
        uc.account_service.sell_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: entered(date),
                quantity: from_surface(micro(1)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
    };
    buy("2024-02-01").await.unwrap();
    sell("2024-05-01").await.unwrap();
    buy("2024-08-01").await.unwrap();
    let dividend = |date: &str| {
        uc.record_dividend(
            &account.id,
            asset.id.clone(),
            entered(date),
            AmountPaid::new(micro(2), Some("USD".to_string()), Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_dividend(
            &account.id,
            cash_asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(100), None, Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(0, None, Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(micro(100), Some("USD".to_string()), Some(0)), // invalid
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc.clone());
    seed(&uc)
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

    uc.record_dividend(
        &account.id,
        asset.id.clone(),
        entered("2024-06-15"),
        AmountPaid::new(micro(200), None, Some(micro(1))),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    uc.account_service
        .buy_holding(
            &account.id,
            TradeOp { asset_id: asset.id.clone(), date: entered("2024-01-15"), quantity: from_surface(micro(10)), unit_price: micro(50), exchange_rate: 900_000, fees: // 0.9 EUR/USD
            0, total_amount: None, note: None },
        )
        .await
        .unwrap();

    let amount_micros = 100_000_000i64; // 100 USD
    let exchange_rate = 900_000i64; // 0.9 EUR/USD
    let tx = uc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
            AmountPaid::new(amount_micros, Some("USD".to_string()), Some(exchange_rate)),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    // 10% of 10 units → 1 unit credited.
    let tx = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered("2024-12-31"),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            "nonexistent-account",
            asset.id.clone(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            &account.id,
            "nonexistent-asset".to_string(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc, asset_svc);

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();

    let tx = uc
        .record_interest(
            &account.id,
            cash_asset.id.clone(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered("2024-06-15"),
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
            entered("2024-06-15"),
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
            entered("2024-06-15"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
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

    let err = uc
        .record_interest(
            &account.id,
            asset.id.clone(),
            entered_the_day_before("2099-01-01"),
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
    let uc = IncomeUseCase::new(account_svc.clone(), asset_svc);
    seed(&uc)
        .record_deposit(&account.id, day("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();
    // Purchase moves cash (−500) under the traded asset's id, not the cash id.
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

    let tx = uc
        .record_interest(
            &account.id,
            cash_asset.id.clone(),
            entered("2024-06-15"),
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
