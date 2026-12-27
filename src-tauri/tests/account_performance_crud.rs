//! Integration tests for the account_performance use case (PRF spec).
//!
//! Exercises the full stack: AccountPerformanceUseCase → AccountService →
//! AssetService → real in-memory SQLite. Covers happy-path end-to-end and the
//! AccountNotFound error propagation path (PRF-016, PRF-027).

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::CorrectionTerms;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TradeOp;
use folioneer_lib::context::account::{
    AccountError, AccountService, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository,
};
use folioneer_lib::context::asset::{
    AssetService, CreateAssetDTO, SqliteAssetCategoryRepository, SqliteAssetPriceRepository,
    SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::context::currency::{
    CurrencyService, SqliteCurrencyPairRepository, SqliteCurrencyRateRepository,
};
use folioneer_lib::use_cases::performance::account_performance::{
    AccountPerformanceResponse, AccountPerformanceUseCase,
};
use sqlx::sqlite::SqlitePoolOptions;
use std::sync::Arc;

async fn make_pool() -> sqlx::Pool<sqlx::Sqlite> {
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

struct Ctx {
    use_case: AccountPerformanceUseCase,
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
}

async fn build_ctx(pool: &sqlx::Pool<sqlx::Sqlite>) -> Ctx {
    let account_service = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let asset_service = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(SqliteAssetPriceRepository::new(pool.clone())),
    ));
    let currency_service = Arc::new(CurrencyService::new(
        Box::new(SqliteCurrencyPairRepository::new(pool.clone())),
        Box::new(SqliteCurrencyRateRepository::new(pool.clone())),
    ));
    let use_case = AccountPerformanceUseCase::new(
        account_service.clone(),
        asset_service.clone(),
        currency_service,
    );
    Ctx {
        use_case,
        account_service,
        asset_service,
    }
}

// Happy-path end-to-end: deposit → year row with correct end_value and gain (PRF-020, PRF-031)
#[tokio::test]
async fn get_account_performance_deposit_end_to_end() {
    let pool = make_pool().await;
    let ctx = build_ctx(&pool).await;
    ctx.asset_service.seed_cash_asset("EUR").await.unwrap();
    let account = ctx
        .account_service
        .create(
            "E2E Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    ctx.account_service
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-06-01")),
            2_000_000_000,
            None,
        )
        .await
        .unwrap();
    let resp: AccountPerformanceResponse = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    assert_eq!(resp.account_name, "E2E Account");
    assert_eq!(resp.currency, "EUR");
    let year_2024 = resp
        .yearly
        .iter()
        .find(|p| p.year == 2024)
        .expect("2024 year row");
    assert_eq!(
        year_2024.end_value, 2_000_000_000,
        "end_value for 2024 must equal deposit amount"
    );
    // gain for the first period (no prior): since_inception carries it (PRF-035).
    // end − 0 − 2000 = 0
    let since_inception = year_2024
        .since_inception
        .as_ref()
        .expect("since_inception present for first period");
    assert_eq!(
        since_inception.gain, 0,
        "gain = end − start(0) − deposit = 0"
    );
}

// Error propagation: AccountNotFound surfaces correctly through the full stack (PRF-016)
#[tokio::test]
async fn get_account_performance_not_found_propagates() {
    let pool = make_pool().await;
    let ctx = build_ctx(&pool).await;
    let err = ctx
        .use_case
        .get_account_performance("does-not-exist", None)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AccountError::AccountNotFound { account_id }
                if account_id == "does-not-exist"
        ),
        "AccountNotFound must propagate with the supplied account_id; got: {err:?}"
    );
}

// End-to-end with a priced EUR stock: end_value = cash + market_value (PRF-020, PRF-022)
#[tokio::test]
async fn get_account_performance_priced_stock_included_in_end_value() {
    let pool = make_pool().await;
    let ctx = build_ctx(&pool).await;
    ctx.asset_service.seed_cash_asset("EUR").await.unwrap();
    let account = ctx
        .account_service
        .create(
            "Stock Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let stock = ctx
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Blue Chip".to_string(),
            reference: "BLU".to_string(),
            isin: None,
            class: folioneer_lib::context::asset::AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 2,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // Deposit 3000 EUR; buy 2 units at 1000 EUR each → cash residual = 1000 EUR
    ctx.account_service
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-02")),
            3_000_000_000,
            None,
        )
        .await
        .unwrap();
    ctx.account_service
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.id.clone(),
                date: EntryDate::on_the_day(day("2024-01-10")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(2_000_000),
                unit_price: 1_000_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Price at year end: 1200 EUR → market_value = 2 × 1200 = 2400 EUR
    ctx.asset_service
        .record_asset_price(&stock.id, day("2024-12-31"), 1200.0)
        .await
        .unwrap();
    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    let year_2024 = resp
        .yearly
        .iter()
        .find(|p| p.year == 2024)
        .expect("2024 row");
    // cash = 1000 EUR, stock = 2400 EUR → end_value = 3400 EUR
    assert_eq!(
        year_2024.end_value, 3_400_000_000,
        "end_value = cash(1000) + stock(2400) = 3400 EUR"
    );
    // gain for the first period (no prior): since_inception carries it (PRF-035).
    // gain = 3400 − 0 − 3000 (deposit) = 400 EUR
    let since_inception = year_2024
        .since_inception
        .as_ref()
        .expect("since_inception present for first period");
    assert_eq!(
        since_inception.gain, 400_000_000,
        "gain must be 400 EUR (stock appreciation)"
    );
}

// PRF-032/086 — an account opened with a zero-cost opening balance (employee
// free shares), liquidated and withdrawn early, then funded by later deposits:
// the lifetime Dietz denominator stays non-positive, so the since-inception
// percentage and the annualized yield are suppressed while the windowed
// period metric keeps computing. Correcting the opening balance's total cost
// releases the lifetime metrics.
#[tokio::test]
async fn zero_cost_opening_balance_suppresses_lifetime_metrics_until_corrected() {
    let pool = make_pool().await;
    let ctx = build_ctx(&pool).await;
    ctx.asset_service.seed_cash_asset("EUR").await.unwrap();
    let account = ctx
        .account_service
        .create(
            "Granted Shares Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let stock = ctx
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Granted Stock".to_string(),
            reference: "GRT".to_string(),
            isin: None,
            class: folioneer_lib::context::asset::AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 2,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // 10 granted units enter at zero typed cost; the market priced them 100 EUR.
    let opening = ctx
        .account_service
        .open_holding(
            &account.id,
            stock.id.clone(),
            EntryDate::on_the_day(day("2019-01-02")),
            folioneer_lib::shared::domain::quantity::from_surface(10_000_000),
            0,
            1_000_000,
        )
        .await
        .unwrap();
    ctx.asset_service
        .record_asset_price(&stock.id, day("2019-01-02"), 100.0)
        .await
        .unwrap();
    // Liquidate at the entry price and withdraw all proceeds.
    ctx.account_service
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock.id.clone(),
                date: EntryDate::on_the_day(day("2019-01-10")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(10_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    ctx.account_service
        .record_withdrawal(
            &account.id,
            EntryDate::on_the_day(day("2019-02-01")),
            1_000_000_000,
            None,
        )
        .await
        .unwrap();
    // Fresh capital the following year.
    ctx.account_service
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2020-06-01")),
            500_000_000,
            None,
        )
        .await
        .unwrap();

    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    let year_2020 = resp
        .yearly
        .iter()
        .find(|p| p.year == 2020)
        .expect("2020 row");
    assert!(
        year_2020
            .period_over_period
            .as_ref()
            .and_then(|m| m.pct)
            .is_some(),
        "windowed period metric must compute (positive window denominator)"
    );
    assert!(
        year_2020
            .since_inception
            .as_ref()
            .and_then(|m| m.pct)
            .is_none(),
        "since-inception % must be suppressed: lifetime flows are 0 (OB) − 1000 + 500"
    );
    assert!(
        year_2020
            .annualized_yield
            .as_ref()
            .and_then(|m| m.pct)
            .is_none(),
        "annualized yield must be suppressed with the since-inception denominator"
    );

    // Correct the opening balance to its entry-date market value (TRX-051).
    ctx.account_service
        .correct_transaction(
            &account.id,
            &opening.id,
            CorrectionTerms {
                date: EntryDate::on_the_day(day("2019-01-02")),
                quantity: folioneer_lib::shared::domain::quantity::from_surface(10_000_000),
                unit_price: 0,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: Some(1_000_000_000),
                note: None,
            },
        )
        .await
        .unwrap();

    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    let year_2020 = resp
        .yearly
        .iter()
        .find(|p| p.year == 2020)
        .expect("2020 row after correction");
    assert!(
        year_2020
            .since_inception
            .as_ref()
            .and_then(|m| m.pct)
            .is_some(),
        "since-inception % must compute once the opening capital is declared"
    );
    assert!(
        year_2020
            .annualized_yield
            .as_ref()
            .and_then(|m| m.pct)
            .is_some(),
        "annualized yield must compute once the opening capital is declared"
    );
}

// #824 / PRF-022A — a holding with no recorded price is worth its cost: brought in by an
// opening balance and never priced, it shows no loss; a later purchase adds its own cost
// and revalues nothing; a recorded price takes over from its date.
#[tokio::test]
async fn prf_022a_an_unpriced_holding_is_worth_its_cost() {
    let pool = make_pool().await;
    let ctx = build_ctx(&pool).await;
    ctx.asset_service.seed_cash_asset("EUR").await.unwrap();
    let account = ctx
        .account_service
        .create(
            "Private".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let asset = ctx
        .asset_service
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Family Company".to_string(),
            reference: "FAM".to_string(),
            isin: None,
            class: folioneer_lib::context::asset::AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let one = folioneer_lib::shared::domain::quantity::from_surface(1_000_000);
    ctx.account_service
        .open_holding(
            &account.id,
            asset.id.clone(),
            EntryDate::on_the_day(day("2023-03-01")),
            one,
            13_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();

    let year = |resp: &AccountPerformanceResponse, year: i32| {
        resp.yearly
            .iter()
            .find(|period| period.year == year)
            .map(|period| {
                (
                    period.end_value,
                    period.since_inception.as_ref().map(|metric| metric.gain),
                )
            })
            .expect("the year's row")
    };
    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    assert_eq!(
        year(&resp, 2023),
        (13_000_000_000, Some(0)),
        "worth what it came in at: no loss that never happened"
    );

    // A purchase at 14 000 adds its cost: 13 000 + 14 000, the first unit not revalued.
    ctx.account_service
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-06-01")),
            14_000_000_000,
            None,
        )
        .await
        .unwrap();
    ctx.account_service
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-06-01")),
                quantity: one,
                unit_price: 14_000_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    assert_eq!(
        year(&resp, 2023).0,
        13_000_000_000,
        "2023 keeps its own cost"
    );
    assert_eq!(year(&resp, 2024).0, 27_000_000_000);

    // A sale at 20 000 realizes its gain and revalues nothing: one unit left at the average
    // cost of 13 500, and 20 000 of cash.
    ctx.account_service
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: asset.id.clone(),
                date: EntryDate::on_the_day(day("2024-09-01")),
                quantity: one,
                unit_price: 20_000_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    assert_eq!(year(&resp, 2024).0, 33_500_000_000);

    // A recorded price takes over from its date.
    ctx.asset_service
        .record_asset_price(&asset.id, day("2024-12-31"), 15000.0)
        .await
        .unwrap();
    let resp = ctx
        .use_case
        .get_account_performance(&account.id, None)
        .await
        .unwrap();
    assert_eq!(
        year(&resp, 2024).0,
        35_000_000_000,
        "one unit at 15 000, and the cash"
    );
    assert_eq!(year(&resp, 2023).0, 13_000_000_000);
}
