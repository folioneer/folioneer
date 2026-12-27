//! Integration tests for the scenarios of a purchase (TRX spec): the account it is recorded
//! in, and what it costs in the account's currency.
//!
//! Exercises the full stack through the public `folioneer_lib` API — `AccountService`,
//! `CorrectionUseCase` — over real in-memory SQLite. No mocks (test-rules.md Tier 3).
//! The portfolio is invented data.

#[path = "common/day.rs"]
mod day;

use day::day;
use folioneer_lib::context::account::AccountEntry;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
mod common;

use common::micro;
use folioneer_lib::context::account::{
    AccountError, AccountService, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository, Transaction,
};
use folioneer_lib::context::asset::{
    AssetClass, AssetService, CreateAssetDTO, SqliteAssetCategoryRepository,
    SqliteAssetPriceRepository, SqliteAssetRepository, SYSTEM_CATEGORY_ID,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::correction::CorrectionUseCase;
use folioneer_lib::use_cases::transaction::trade::TradeUseCase;
use std::sync::Arc;

struct Ctx {
    accounts: Arc<AccountService>,
    assets: Arc<AssetService>,
    recording: CorrectionUseCase,
    trade: TradeUseCase,
    cash: CashUseCase,
}

async fn ctx() -> Ctx {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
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
    Ctx {
        trade: TradeUseCase::new(accounts.clone(), assets.clone()),
        recording: CorrectionUseCase::new(accounts.clone(), assets.clone()),
        cash: CashUseCase::new(accounts.clone(), assets.clone()),
        accounts,
        assets,
    }
}

async fn asset(ctx: &Ctx, currency: &str) -> String {
    ctx.assets
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Acme".into(),
            reference: "ACM".into(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.into(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.into(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .expect("asset")
        .id
}

/// An account in dollars, with cash to buy with.
async fn dollar_account(ctx: &Ctx, name: &str) -> String {
    let account = ctx
        .accounts
        .create_classified(AccountEntry {
            name: name.into(),
            bank_name: String::new(),
            currency: "USD".into(),
            management_fees_enabled: false,
            country: None,
            wrapper: None,
        })
        .await
        .expect("account");
    ctx.cash
        .record_deposit(
            &account.id,
            EntryDate::on_the_day(day("2024-01-01")),
            micro(10_000),
            None,
        )
        .await
        .expect("deposit");
    account.id
}

/// 10 units at 50.00, no fees; `total` is the typed total, if one is.
async fn buy(
    ctx: &Ctx,
    account: &str,
    asset: &str,
    rate: i64,
    total: Option<i64>,
) -> Result<Transaction, AccountError> {
    ctx.trade
        .buy_holding(
            account,
            TradeFigures {
                asset_id: asset.into(),
                date: EntryDate::on_the_day(day("2024-02-01")),
                quantity: from_surface(micro(10)),
                unit_price: if total.is_some() { 0 } else { micro(50) },
                exchange_rate: Some(rate),
                fees: 0,
                total_amount: total,
                note: None,
            },
        )
        .await
}

async fn units_held(ctx: &Ctx, account: &str, asset: &str) -> i64 {
    ctx.accounts
        .get_holdings_for_account(account)
        .await
        .expect("holdings")
        .iter()
        .filter(|holding| holding.asset_id == asset)
        .map(|holding| holding.quantity)
        .sum()
}

// TRX-S1 — a purchase entered in the wrong account is deleted and recorded again in the right
// one: the first no longer holds the units, the second does.
#[tokio::test]
async fn a_purchase_in_the_wrong_account_is_recorded_again_in_the_right_one() {
    let ctx = ctx().await;
    let (broker, savings) = (
        dollar_account(&ctx, "Broker").await,
        dollar_account(&ctx, "Savings").await,
    );
    let asset = asset(&ctx, "USD").await;
    let wrong = buy(&ctx, &broker, &asset, micro(1), None)
        .await
        .expect("purchase");

    ctx.recording
        .cancel_transaction(&broker, &wrong.id)
        .await
        .expect("deletion");
    buy(&ctx, &savings, &asset, micro(1), None)
        .await
        .expect("purchase");

    assert_eq!(units_held(&ctx, &broker, &asset).await, 0);
    assert_eq!(
        units_held(&ctx, &savings, &asset).await,
        from_surface(micro(10))
    );
}

// TRX-S2, TRX-021, TRX-023A, TRX-026 — an asset in euros bought from an account in dollars:
// refused with no rate, its total typed or not; at 1.08 it costs 540.00 $.
#[tokio::test]
async fn a_purchase_between_two_currencies_costs_its_converted_price() {
    let ctx = ctx().await;
    let account = dollar_account(&ctx, "Dollars").await;
    let asset = asset(&ctx, "EUR").await;
    for total in [None, Some(micro(540))] {
        let refused = buy(&ctx, &account, &asset, 0, total).await;
        assert!(
            matches!(refused, Err(AccountError::ExchangeRateNotPositive)),
            "{refused:?}"
        );
    }

    let bought = buy(&ctx, &account, &asset, 1_080_000, None)
        .await
        .expect("purchase");
    assert_eq!(bought.total_amount, micro(540));
}

// TRX-S3 — an asset in the account's currency costs its price.
#[tokio::test]
async fn a_purchase_within_one_currency_costs_its_price() {
    let ctx = ctx().await;
    let account = dollar_account(&ctx, "Dollars").await;
    let asset = asset(&ctx, "USD").await;
    let bought = buy(&ctx, &account, &asset, micro(1), None)
        .await
        .expect("purchase");
    assert_eq!(bought.total_amount, micro(500));
}
