use super::response::holding_order;
use super::*;
use crate::context::account::entered;
use crate::context::account::TradeOp;
use crate::context::account::TransferTerms;
use crate::context::account::{
    Account, AccountService, Holding, HoldingRepository, PeriodWindowStarts,
    SqliteAccountRepository, SqliteHoldingRepository, SqliteTransactionRepository,
    ThresholdDirection,
};
use crate::context::account::{PaidIn, PaymentTerms};
use crate::context::asset::AssetService;
use crate::context::asset::{
    AssetClass, CreateAssetDTO, SqliteAssetCategoryRepository, SqliteAssetRepository,
    SYSTEM_CATEGORY_ID,
};
use crate::core::cash::{is_cash_asset, system_cash_asset_id};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;
use jiff::civil::Date;
use sqlx::sqlite::SqlitePoolOptions;

async fn setup(pool: &sqlx::Pool<sqlx::Sqlite>) -> (Arc<AccountService>, Arc<AssetService>) {
    let account_svc = Arc::new(AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    ));
    let asset_svc = Arc::new(AssetService::new(
        Box::new(SqliteAssetRepository::new(pool.clone())),
        Box::new(SqliteAssetCategoryRepository::new(pool.clone())),
        Box::new(crate::context::asset::SqliteAssetPriceRepository::new(
            pool.clone(),
        )),
    ));
    (account_svc, asset_svc)
}

/// The fee schedules of `pool`, written through their use case.
fn schedules(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
) -> crate::use_cases::transaction::fee_schedule::FeeScheduleUseCase {
    crate::use_cases::transaction::fee_schedule::FeeScheduleUseCase::new(
        account_svc.clone(),
        fee_schedules(pool),
    )
}

fn fee_schedules(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<FeeScheduleService> {
    crate::shared::infrastructure::container::AppContainer::build(pool.clone(), None, None, None)
        .fee_schedules
}

fn holding_notes(pool: &sqlx::Pool<sqlx::Sqlite>) -> Arc<HoldingNoteService> {
    crate::shared::infrastructure::container::AppContainer::build(pool.clone(), None, None, None)
        .holding_notes
}

async fn enable_management_fees(svc: &AccountService, account: &Account) -> Account {
    svc.update(
        account.id.clone(),
        account.name.clone(),
        String::new(),
        account.currency.clone(),
        true,
    )
    .await
    .unwrap()
}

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

// ACD-012 — unknown account returns AccountError::AccountNotFound with id payload
#[tokio::test]
async fn unknown_account_returns_error() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let err = uc
        .get_account_details("nonexistent-id", None)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AccountError::AccountNotFound { account_id }
                if account_id == "nonexistent-id"
        ),
        "got: {err:?}"
    );
}

// ACD-020 — holdings with quantity == 0 are excluded; ACD-034 — total_holding_count counts all
#[tokio::test]
async fn zero_quantity_holdings_excluded_from_active() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "AAPL".to_string(),
            reference: "AAPL".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Insert a zero-quantity holding directly via repo
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(Holding::new(account.id.clone(), asset.id.clone(), 0, 0, 0, None).unwrap())
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    assert_eq!(resp.holdings.len(), 0, "active holdings should be empty");
    assert_eq!(
        resp.total_holding_count, 1,
        "total count should include zero-qty holding"
    );
    assert_eq!(resp.total_cost_basis, 0);
}

// ACD-023/024 — cost basis uses i128 intermediates; ACD-031 — total_cost_basis is sum
#[tokio::test]
async fn cost_basis_and_total_computed_correctly() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "Portfolio".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Bond".to_string(),
            reference: "BOND".to_string(),
            isin: None,
            class: AssetClass::Bonds,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // 2.0 units at 100.00 → cost_basis = 200_000_000 micros = 200.00
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000), // 2.0 units
                100_000_000,                                              // 100.00
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    assert_eq!(resp.holdings.len(), 1);
    assert_eq!(resp.holdings[0].cost_basis, 200_000_000);
    assert_eq!(resp.total_cost_basis, 200_000_000);
}

// ACD-021 — holdings for archived assets are included (quantity > 0)
#[tokio::test]
async fn archived_asset_holding_included() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "Archived Test".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Archived Stock".to_string(),
            reference: "ARCH".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 2,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Archive the asset
    asset_svc.archive_asset(&asset.id).await.unwrap();

    // Insert a positive-quantity holding for the archived asset
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                50_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    assert_eq!(
        resp.holdings.len(),
        1,
        "archived asset holding should be included"
    );
    assert_eq!(resp.holdings[0].asset_reference, "ARCH");
}

// ACD-032 — account_name is present in the response
#[tokio::test]
async fn account_name_present_in_response() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "My Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.account_name, "My Account");
}

// ACD-043 — Holding entity exposes last_sold_date: Option<String> and total_realized_pnl: i64
#[tokio::test]
async fn holding_entity_carries_last_sold_date_and_total_realized_pnl() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("X".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "A".to_string(),
            reference: "A".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                0,
                50_000_000,
                15_000_000, // total_realized_pnl
                Some(day("2026-01-15")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let holdings = holding_repo.get_by_account(&account.id).await.unwrap();
    assert_eq!(holdings.len(), 1);
    assert_eq!(holdings[0].total_realized_pnl, 15_000_000);
    assert_eq!(holdings[0].last_sold_date, Some(day("2026-01-15")));
}

// ACD-044 — closed_holdings contains holdings with quantity == 0; active holdings do not
#[tokio::test]
async fn closed_holdings_contains_zero_qty_holdings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acct".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Closed Co".to_string(),
            reference: "CC".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                0,
                50_000_000,
                5_000_000,
                Some(day("2025-12-01")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.holdings.len(), 0);
    assert_eq!(resp.closed_holdings.len(), 1);
    assert_eq!(resp.closed_holdings[0].asset_reference, "CC");
}

// ACD-044 — closed holdings are enriched with asset_name and asset_reference
#[tokio::test]
async fn closed_holdings_enriched_with_asset_metadata() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acct".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Meta Inc".to_string(),
            reference: "META".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id,
                0,
                0,
                1_000_000,
                Some(day("2026-03-10")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.closed_holdings[0].asset_name, "Meta Inc");
    assert_eq!(resp.closed_holdings[0].asset_reference, "META");
}

// ACD-045 — ClosedHoldingDetail.realized_pnl equals Holding.total_realized_pnl
#[tokio::test]
async fn closed_holding_detail_realized_pnl_matches_holding() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("P".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Q".to_string(),
            reference: "Q".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id,
                0,
                0,
                42_000_000,
                Some(day("2026-02-01")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.closed_holdings[0].realized_pnl, 42_000_000);
}

// DIV-073 — ClosedHoldingDetail.dividends_received sums Dividend cash for the position
#[tokio::test]
async fn closed_holding_detail_carries_dividends_received() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("P".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Q".to_string(),
            reference: "Q".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // Cash deposit establishes the cash holding the dividends credit into.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2025-01-05"), 100_000_000, None)
        .await
        .unwrap();
    // Two dividends recorded over the life of the (now closed) position.
    account_svc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            PaymentTerms::new(
                entered("2025-06-01"),
                3_000_000,
                PaidIn::new("EUR", 1_000_000),
                None,
            ),
        )
        .await
        .unwrap();
    account_svc
        .record_dividend(
            &account.id,
            asset.id.clone(),
            PaymentTerms::new(
                entered("2025-09-01"),
                2_000_000,
                PaidIn::new("EUR", 1_000_000),
                None,
            ),
        )
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id,
                0,
                0,
                42_000_000,
                Some(day("2026-02-01")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.closed_holdings[0].dividends_received, 5_000_000);
}

// ACD-045 — last_sold_date on ClosedHoldingDetail is non-optional String from Holding
#[tokio::test]
async fn closed_holding_detail_last_sold_date_is_non_optional() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("D".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "E".to_string(),
            reference: "E".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id,
                0,
                0,
                0,
                Some(day("2025-11-30")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.closed_holdings[0].last_sold_date, day("2025-11-30"));
}

// ACD-045 — holdings with last_sold_date == None are excluded from closed_holdings
#[tokio::test]
async fn holding_without_last_sold_date_excluded_from_closed_holdings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("F".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "G".to_string(),
            reference: "G".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    // qty=0 but no last_sold_date — should not appear in closed_holdings
    holding_repo
        .upsert(Holding::new(account.id.clone(), asset.id, 0, 0, 0, None).unwrap())
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.closed_holdings.len(), 0);
}

// ACD-046 — closed_holdings sorted by asset_name ascending
#[tokio::test]
async fn closed_holdings_sorted_by_asset_name_ascending() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("H".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    for (name, reference) in [("Zebra", "ZBR"), ("Alpha", "ALP"), ("Mango", "MNG")] {
        let asset = asset_svc
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.to_string(),
                reference: reference.to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                risk_level: 1,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap();
        holding_repo
            .upsert(
                Holding::new(
                    account.id.clone(),
                    asset.id,
                    0,
                    0,
                    0,
                    Some(day("2026-01-01")),
                )
                .unwrap(),
            )
            .await
            .unwrap();
    }

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let names: Vec<&str> = resp
        .closed_holdings
        .iter()
        .map(|h| h.asset_name.as_str())
        .collect();
    assert_eq!(names, vec!["Alpha", "Mango", "Zebra"]);
}

// ACD-047 — total_realized_pnl is sum across ALL holdings (active + closed)
#[tokio::test]
async fn total_realized_pnl_sums_active_and_closed_holdings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("I".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());

    // Active holding with partial sells (pnl = 10)
    let asset1 = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Active".to_string(),
            reference: "ACT".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset1.id,
                crate::shared::domain::quantity::from_surface(1_000_000),
                50_000_000,
                10_000_000,
                Some(day("2025-06-01")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    // Closed holding (pnl = 25)
    let asset2 = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Closed".to_string(),
            reference: "CLO".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset2.id,
                0,
                0,
                25_000_000,
                Some(day("2026-01-10")),
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.total_realized_pnl, 35_000_000);
}

// ACD-047 — total_realized_pnl is 0 when no holdings have realized P&L
#[tokio::test]
async fn total_realized_pnl_is_zero_when_no_sells() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("J".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.total_realized_pnl, 0);
}

// ACD-050 — closed_holdings is empty list when no closed positions exist
#[tokio::test]
async fn closed_holdings_empty_when_no_closed_positions() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("K".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert!(resp.closed_holdings.is_empty());
}

// MKT-031 — unrealized_pnl is None on a HoldingDetail when no price has been recorded
#[tokio::test]
async fn holding_detail_unrealized_pnl_is_none_when_no_price() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id,
                crate::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert!(resp.holdings[0].unrealized_pnl.is_none());
    assert!(resp.holdings[0].current_price.is_none());
}

// MKT-033 — unrealized_pnl is computed when asset currency matches account currency
#[tokio::test]
async fn holding_detail_unrealized_pnl_computed_same_currency() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(), // same as account
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // 2 units at avg_price 100.00 → cost_basis = 200.00
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    // current_price = 110.00 → unrealized_pnl = (110 - 100) * 2 = 20.00
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.holdings[0].unrealized_pnl, Some(20_000_000));
}

// FXR-034 — unrealized_pnl is None when a foreign holding has no usable rate
// (amends MKT-034: mismatch alone no longer forces None — only rate absence does)
#[tokio::test]
async fn holding_detail_unrealized_pnl_is_none_on_currency_mismatch() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(), // differs from account EUR
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    // current_price present (raw asset-currency price), but P&L is None — no usable rate
    assert!(resp.holdings[0].current_price.is_some());
    assert!(resp.holdings[0].unrealized_pnl.is_none());
    assert!(resp.holdings[0].performance_pct.is_none());
}

// #824 / PRF-022A / ACD-052 / MKT-143 — a holding with no recorded price shows its cost
// as its value, and no price.
#[tokio::test]
async fn prf_022a_an_unpriced_holding_shows_its_cost_as_value_and_no_price() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Family Company".to_string(),
            reference: "FAM".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    account_svc
        .open_holding(
            &account.id,
            asset.id.clone(),
            entered("2023-03-01"),
            crate::shared::domain::quantity::from_surface(2_000_000),
            26_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    // Live, and on a past date: 2 units that came in for 26 000.
    for as_of in [None, Some(day("2024-06-30"))] {
        let resp = uc.get_account_details(&account.id, as_of).await.unwrap();
        let holding = &resp.holdings[0];
        assert_eq!(holding.market_value, 26_000_000_000);
        assert_eq!(holding.current_value, Some(26_000_000_000));
        assert_eq!(resp.total_global_value, 26_000_000_000);
        assert_eq!(holding.current_price, None, "the price shown stays none");
        assert_eq!(holding.current_price_date, None);
        assert_eq!(holding.unrealized_pnl, None);
    }
}

// ACD-052 — market_value is the priced holding's value in account currency and
// matches its contribution to total_global_value
#[tokio::test]
async fn market_value_present_for_priced_same_currency_holding() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    // 2 units × 110.00 = 220.00 in account currency
    assert_eq!(resp.holdings[0].market_value, 220_000_000);
    assert_eq!(resp.total_global_value, 220_000_000);
}

/// A crypto asset held in the account, priced at `price_date` (MKT-205: outdated past five
/// business days).
async fn held_crypto_priced_on(
    pool: &sqlx::SqlitePool,
    asset_svc: &AssetService,
    account_id: &str,
    symbol: &str,
    price_date: &str,
) -> String {
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: symbol.to_string(),
            reference: symbol.to_string(),
            isin: None,
            class: AssetClass::DigitalAsset,
            currency: "EUR".to_string(),
            risk_level: 5,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account_id.to_string(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset.id, day(price_date), 100.0)
        .await
        .unwrap();
    asset.id
}

// WOF-022 / WOF-030 (#550) — a Lost write-off is kept apart as the holding's lost amount,
// inside its realized P&L, read back through storage; corrected to Dust, it is not.
#[tokio::test]
async fn wof_022_a_lost_write_off_is_kept_apart_and_its_reason_corrected() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let account = make_eur_account(&account_svc).await;
    let asset_id = make_stock(&asset_svc, "COIN", "EUR").await;
    account_svc
        .open_holding(
            &account.id,
            asset_id.clone(),
            entered("2024-01-02"),
            from_surface(10_000_000),
            1_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();
    let lost = account_svc
        .record_write_off(
            &account.id,
            asset_id.clone(),
            entered("2024-03-01"),
            from_surface(2_000_000),
            crate::context::account::WriteOffReason::Lost,
            None,
        )
        .await
        .unwrap();
    account_svc
        .record_write_off(
            &account.id,
            asset_id.clone(),
            entered("2024-03-02"),
            from_surface(1_000_000),
            crate::context::account::WriteOffReason::NetworkFee,
            None,
        )
        .await
        .unwrap();

    let uc = AccountDetailsUseCase::new(
        Arc::clone(&account_svc) as Arc<AccountService>,
        Arc::clone(&asset_svc) as Arc<dyn AssetServiceContract>,
        make_currency_service_with_no_rate(),
    );
    let read = |resp: &AccountDetailsResponse| {
        let h = resp
            .holdings
            .iter()
            .find(|h| h.asset_name == "COIN")
            .unwrap();
        (h.quantity.clone(), h.realized_pnl, h.realized_lost)
    };
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(read(&resp), ("7".to_string(), -300_000_000, -200_000_000));
    // The dated view counts the write-offs dated on or before its date.
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-03-01")))
        .await
        .unwrap();
    assert_eq!(read(&resp), ("8".to_string(), -200_000_000, -200_000_000));

    account_svc
        .correct_write_off(
            &account.id,
            &lost.id,
            entered("2024-03-01"),
            from_surface(2_000_000),
            crate::context::account::WriteOffReason::Dust,
            None,
        )
        .await
        .unwrap();
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(read(&resp), ("7".to_string(), -300_000_000, 0));
}

// MKT-231 (#529) — a holding lists the reported splits the account held through without
// recording one; the past-date view lists none.
#[tokio::test]
async fn mkt_231_a_holding_lists_its_unrecorded_splits_in_the_live_view_only() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let asset_id = make_stock(&asset_svc, "SPLIT", "EUR").await;
    account_svc
        .open_holding(
            &account.id,
            asset_id.clone(),
            entered("2020-01-02"),
            from_surface(10_000_000),
            1_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();
    let today = jiff::ZonedDateTime::now().date();
    asset_svc
        .record_reported_splits(
            &asset_id,
            day("2000-01-01"),
            &[
                crate::context::asset::DatedSplitFactor {
                    date: today,
                    new: 2,
                    old: 1,
                },
                crate::context::asset::DatedSplitFactor {
                    date: day("2099-01-01"),
                    new: 3,
                    old: 1,
                },
            ],
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let live = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = live
        .holdings
        .iter()
        .find(|h| h.asset_name == "SPLIT")
        .unwrap();
    assert_eq!(
        holding.unrecorded_splits,
        vec![UnrecordedSplit {
            date: today,
            new: 2,
            old: 1
        }],
        "today's split is unrecorded, a split dated after today not yet"
    );
    let past = uc
        .get_account_details(&account.id, Some(today))
        .await
        .unwrap();
    assert!(past.holdings.iter().all(|h| h.unrecorded_splits.is_empty()));
}

// MKT-205/206 — each holding says whether its price is outdated, and the account counts
// them: an old crypto price is, today's is not, a custom asset and a missing price never.
#[tokio::test]
async fn mkt_206_each_holding_says_whether_its_price_is_outdated_and_the_account_counts_them() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let today = jiff::ZonedDateTime::now().date().to_string();
    held_crypto_priced_on(&pool, &asset_svc, &account.id, "OLD", "2026-01-02").await;
    held_crypto_priced_on(&pool, &asset_svc, &account.id, "NEW", &today).await;
    held_asset(
        &pool,
        &asset_svc,
        &account.id,
        "CUSTOM",
        "EUR",
        1_000_000,
        Some(10.0),
    )
    .await;
    held_asset(&pool, &asset_svc, &account.id, "NP", "EUR", 1_000_000, None).await;

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let outdated = |name: &str| {
        resp.holdings
            .iter()
            .find(|h| h.asset_name == name)
            .unwrap()
            .price_outdated
    };
    assert!(outdated("OLD"));
    assert!(!outdated("NEW"));
    assert!(!outdated("CUSTOM"), "a custom asset is never outdated");
    assert!(!outdated("NP"), "no price is not an outdated price");
    assert_eq!(resp.outdated_price_count, 1);
}

async fn held_asset(
    pool: &sqlx::SqlitePool,
    asset_svc: &AssetService,
    account_id: &str,
    name: &str,
    currency: &str,
    quantity: i64,
    price: Option<f64>,
) -> String {
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: name.to_string(),
            reference: name.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account_id.to_string(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(quantity),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    if let Some(price) = price {
        asset_svc
            .record_asset_price(&asset.id, day("2026-01-01"), price)
            .await
            .unwrap();
    }
    asset.id
}

// MKT-143 / DEBT-033 — the current value is price × quantity in the asset's own
// currency, computed by the backend even when no rate converts it to the account's.
#[tokio::test]
async fn mkt_143_current_value_is_price_times_quantity_in_the_asset_currency() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    held_asset(
        &pool,
        &asset_svc,
        &account.id,
        "US",
        "USD",
        2_000_000,
        Some(110.0),
    )
    .await;
    held_asset(&pool, &asset_svc, &account.id, "NP", "EUR", 1_000_000, None).await;

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let us = resp.holdings.iter().find(|h| h.asset_name == "US").unwrap();
    assert_eq!(us.current_value, Some(220_000_000));
    assert_eq!(us.market_value, 200_000_000, "its cost, no USD→EUR rate");
    // PRF-022A — no recorded price: its cost, the asset being in the account's currency.
    let unpriced = resp.holdings.iter().find(|h| h.asset_name == "NP").unwrap();
    assert_eq!(unpriced.current_value, Some(100_000_000));
    assert_eq!(unpriced.current_price, None);
}

// ACD-052 / DEBT-033 — the weight is the holding's share of the Global Value in
// micro-percent, None for a holding without a market value.
#[tokio::test]
async fn acd_052_weight_is_the_holding_share_of_the_global_value() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    held_asset(
        &pool,
        &asset_svc,
        &account.id,
        "X",
        "EUR",
        2_000_000,
        Some(110.0),
    )
    .await;
    held_asset(
        &pool,
        &asset_svc,
        &account.id,
        "Y",
        "EUR",
        1_000_000,
        Some(180.0),
    )
    .await;
    held_asset(&pool, &asset_svc, &account.id, "NP", "EUR", 1_000_000, None).await;

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let weight = |name: &str| {
        resp.holdings
            .iter()
            .find(|h| h.asset_name == name)
            .unwrap()
            .weight_pct
    };
    // PRF-022A — NP has no recorded price and is worth its cost, 100.
    assert_eq!(resp.total_global_value, 500_000_000);
    assert_eq!(weight("X"), Some(44_000_000), "220 / 500 = 44 %");
    assert_eq!(weight("Y"), Some(36_000_000));
    assert_eq!(weight("NP"), Some(20_000_000));
}

// ACD-052 / PRF-022A / FXR-034 — market_value is its cost for a holding with no recorded
// price, and for a foreign holding with a price and no usable FX rate
#[tokio::test]
async fn fxr_034_market_value_is_the_cost_without_a_price_or_a_usable_rate() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let unpriced = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "NoPrice".to_string(),
            reference: "NOP".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let foreign = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "NoRate".to_string(),
            reference: "NOR".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    for asset_id in [unpriced.id.clone(), foreign.id.clone()] {
        holding_repo
            .upsert(
                Holding::new(
                    account.id.clone(),
                    asset_id,
                    crate::shared::domain::quantity::from_surface(1_000_000),
                    100_000_000,
                    0,
                    None,
                )
                .unwrap(),
            )
            .await
            .unwrap();
    }
    asset_svc
        .record_asset_price(&foreign.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    for holding in &resp.holdings {
        assert_eq!(
            holding.market_value, 100_000_000,
            "asset {}",
            holding.asset_name
        );
    }
    assert_eq!(resp.total_global_value, 200_000_000);
}

// ACD-052 — the Cash Holding's market_value is its balance (already account currency)
#[tokio::test]
async fn market_value_of_cash_holding_is_its_balance() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2026-01-05"), 100_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let cash = resp
        .holdings
        .iter()
        .find(|h| crate::core::cash::is_cash_asset(&h.asset_id))
        .expect("cash holding present");
    assert_eq!(cash.market_value, 100_000_000);
    assert_eq!(resp.total_global_value, 100_000_000);
}

// FEE-074 — the active schedule's annual rate is exposed on the holding line;
// assets without a schedule carry None
#[tokio::test]
async fn fee_074_holding_detail_carries_active_schedule_rate() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    let mut asset_ids = Vec::new();
    for (name, reference) in [("Scheduled Fund", "SFD"), ("Plain Stock", "PLS")] {
        let asset = asset_svc
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.to_string(),
                reference: reference.to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                risk_level: 1,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap();
        holding_repo
            .upsert(
                Holding::new(
                    account.id.clone(),
                    asset.id.clone(),
                    crate::shared::domain::quantity::from_surface(1_000_000),
                    100_000_000,
                    0,
                    None,
                )
                .unwrap(),
            )
            .await
            .unwrap();
        asset_ids.push(asset.id);
    }
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            asset_ids[0].clone(),
            1_500_000, // 1.5% annual
            crate::context::fee_schedule::FeeFrequency::Annually,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate())
            .with_fee_schedules(fee_schedules(&pool));
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let scheduled = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "SFD")
        .unwrap();
    let plain = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "PLS")
        .unwrap();
    assert_eq!(scheduled.fee_rate_percent_micros, Some(1_500_000));
    assert_eq!(plain.fee_rate_percent_micros, None);
}

// HNO-040 — the live read carries the note on the right HoldingDetail, with
// alarm_triggered computed from the current price (HNO-030); un-noted
// holdings and the cash row carry no note fields.
#[tokio::test]
async fn live_view_carries_note_on_the_right_holding_with_computed_alarm() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let noted_asset_id = make_stock(&asset_svc, "Noted Stock", "EUR").await;
    let plain_asset_id = make_stock(&asset_svc, "Plain Stock", "EUR").await;
    deposit_and_buy(
        &account_svc,
        &account.id,
        &noted_asset_id,
        "2026-01-15",
        1_000_000,
        100_000_000,
    )
    .await;
    deposit_and_buy(
        &account_svc,
        &account.id,
        &plain_asset_id,
        "2026-01-15",
        1_000_000,
        100_000_000,
    )
    .await;
    // current_price = 110.00 (asset currency) < threshold 120.00 → Below triggers.
    asset_svc
        .record_asset_price(&noted_asset_id, day("2026-01-16"), 110.0)
        .await
        .unwrap();
    let notes = holding_notes(&pool);
    notes
        .upsert_holding_note(
            &account.id,
            noted_asset_id.clone(),
            "buy more below 120".to_string(),
            Some(120_000_000),
            Some(crate::context::account::ThresholdDirection::Below),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate())
            .with_holding_notes(notes);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let noted = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == noted_asset_id)
        .unwrap();
    assert_eq!(noted.note_text.as_deref(), Some("buy more below 120"));
    assert_eq!(noted.note_threshold_price, Some(120_000_000));
    assert_eq!(
        noted.note_threshold_direction,
        Some(ThresholdDirection::Below)
    );
    assert!(
        noted.note_alarm_triggered,
        "price 110 < threshold 120 must trigger the Below alarm"
    );

    let plain = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == plain_asset_id)
        .unwrap();
    assert!(plain.note_text.is_none());
    assert!(plain.note_threshold_price.is_none());
    assert!(plain.note_threshold_direction.is_none());
    assert!(!plain.note_alarm_triggered);

    let cash = resp
        .holdings
        .iter()
        .find(|h| is_cash_asset(&h.asset_id))
        .unwrap();
    assert!(cash.note_text.is_none());
    assert!(!cash.note_alarm_triggered);
}

// HNO-030 — the alarm stays silent while the price sits on the wrong side of
// the threshold (no persisted state to reset).
#[tokio::test]
async fn live_view_alarm_not_triggered_when_price_on_armed_side() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let asset_id = make_stock(&asset_svc, "Armed Stock", "EUR").await;
    deposit_and_buy(
        &account_svc,
        &account.id,
        &asset_id,
        "2026-01-15",
        1_000_000,
        100_000_000,
    )
    .await;
    // current_price = 130.00 > threshold 120.00 → Below stays armed.
    asset_svc
        .record_asset_price(&asset_id, day("2026-01-16"), 130.0)
        .await
        .unwrap();
    let notes = holding_notes(&pool);
    notes
        .upsert_holding_note(
            &account.id,
            asset_id.clone(),
            "buy more below 120".to_string(),
            Some(120_000_000),
            Some(crate::context::account::ThresholdDirection::Below),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate())
            .with_holding_notes(notes);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let noted = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap();
    assert_eq!(noted.note_text.as_deref(), Some("buy more below 120"));
    assert!(!noted.note_alarm_triggered);
}

// HNO-040 — the as-of (historical) read omits notes entirely, even when the
// pair carries one in the live view.
#[tokio::test]
async fn as_of_view_omits_notes() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let asset_id = make_stock(&asset_svc, "Noted Stock", "EUR").await;
    deposit_and_buy(
        &account_svc,
        &account.id,
        &asset_id,
        "2026-01-15",
        1_000_000,
        100_000_000,
    )
    .await;
    asset_svc
        .record_asset_price(&asset_id, day("2026-01-16"), 110.0)
        .await
        .unwrap();
    let notes = holding_notes(&pool);
    notes
        .upsert_holding_note(
            &account.id,
            asset_id.clone(),
            "buy more below 120".to_string(),
            Some(120_000_000),
            Some(crate::context::account::ThresholdDirection::Below),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate())
            .with_holding_notes(notes);
    let resp = uc
        .get_account_details(&account.id, Some(day("2026-01-20")))
        .await
        .unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap();
    assert!(holding.note_text.is_none(), "as-of view must omit the note");
    assert!(holding.note_threshold_price.is_none());
    assert!(holding.note_threshold_direction.is_none());
    assert!(!holding.note_alarm_triggered);
}

// ACD-058 / TODO-084 — the capital brought in adds the opening balances at their cost to
// the net cash input: positions costing 50 000 and a deposit of 500 bring in 50 500.
#[tokio::test]
async fn acd_058_capital_brought_in_counts_opening_balances_at_their_cost() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Opened EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    account_svc
        .open_holding(
            &account.id,
            stock.clone(),
            entered(&iso(today - jiff::Span::new().days(30))),
            from_surface(100_000_000),
            50_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();
    account_svc
        .record_deposit(
            &account.id,
            entered(&iso(today - jiff::Span::new().days(20))),
            500_000_000,
            None,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.total_net_cash_input, 500_000_000);
    assert_eq!(resp.total_capital_brought_in, 50_500_000_000);
    let before_the_deposit = uc
        .get_account_details(
            &account.id,
            Some(day(&iso(today - jiff::Span::new().days(25)))),
        )
        .await
        .unwrap();
    assert_eq!(before_the_deposit.total_capital_brought_in, 50_000_000_000);
}

// TRF-076 / ACD-053, ACD-058 — a cash transfer is never in the net cash input; the
// capital brought in counts it as a transfer, at the cash each side moved: 1 000
// deposited and 300 sent leave 700 brought in, and bring 300 into the other account.
#[tokio::test]
async fn trf_076_the_capital_brought_in_counts_a_cash_transfer() {
    use crate::context::account::CashTransferFigures;

    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let sending = make_eur_account(&account_svc).await;
    let receiving = account_svc
        .create(
            "Receiving".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    account_svc
        .record_deposit(
            &sending.id,
            entered(&iso(today - jiff::Span::new().days(30))),
            1_000_000_000,
            None,
        )
        .await
        .unwrap();
    account_svc
        .record_cash_transfer(
            &sending.id,
            &receiving.id,
            CashTransferFigures {
                date: entered(&iso(today - jiff::Span::new().days(10))),
                amount: 300_000_000,
                exchange_rate: 1_000_000,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let sent = uc.get_account_details(&sending.id, None).await.unwrap();
    assert_eq!(
        (sent.total_net_cash_input, sent.total_capital_brought_in),
        (1_000_000_000, 700_000_000)
    );
    let received = uc.get_account_details(&receiving.id, None).await.unwrap();
    assert_eq!(
        (
            received.total_net_cash_input,
            received.total_capital_brought_in
        ),
        (0, 300_000_000)
    );
    let before_the_transfer = uc
        .get_account_details(
            &sending.id,
            Some(day(&iso(today - jiff::Span::new().days(20)))),
        )
        .await
        .unwrap();
    assert_eq!(before_the_transfer.total_capital_brought_in, 1_000_000_000);
}

// #649 / ACD-058, TRF-026 (owner, 2026-10-25) — a transfer in brings its cost in, a
// transfer out takes its cost out: positions costing 1 000, 4 of 10 units sent, bring in
// 600 on the sending account and 400 on the receiving one, as PRF-035 counts them.
#[tokio::test]
async fn acd_058_capital_brought_in_counts_a_transfer_at_its_cost() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let sending = make_eur_account(&account_svc).await;
    let receiving = account_svc
        .create(
            "Receiving".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Moved EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    account_svc
        .open_holding(
            &sending.id,
            stock.clone(),
            entered(&iso(today - jiff::Span::new().days(30))),
            from_surface(10_000_000),
            1_000_000_000,
            1_000_000,
        )
        .await
        .unwrap();
    account_svc
        .record_transfer(
            &sending.id,
            &receiving.id,
            stock.clone(),
            TransferTerms {
                date: entered(&iso(today - jiff::Span::new().days(10))),
                quantity_sent: from_surface(4_000_000),
                quantity_received: from_surface(4_000_000),
                exchange_rate: 1_000_000,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let sent = uc.get_account_details(&sending.id, None).await.unwrap();
    assert_eq!(sent.total_capital_brought_in, 600_000_000);
    let received = uc.get_account_details(&receiving.id, None).await.unwrap();
    assert_eq!(received.total_capital_brought_in, 400_000_000);
    let before_the_transfer = uc
        .get_account_details(
            &sending.id,
            Some(day(&iso(today - jiff::Span::new().days(20)))),
        )
        .await
        .unwrap();
    assert_eq!(before_the_transfer.total_capital_brought_in, 1_000_000_000);
    let received_as_of = uc
        .get_account_details(
            &receiving.id,
            Some(day(&iso(today - jiff::Span::new().days(5)))),
        )
        .await
        .unwrap();
    assert_eq!(received_as_of.total_capital_brought_in, 400_000_000);
}

// ACD-053 — total_net_cash_input sums deposits minus withdrawals since inception
#[tokio::test]
async fn net_cash_input_sums_deposits_minus_withdrawals() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2026-01-05"), 100_000_000, None)
        .await
        .unwrap();
    account_svc
        .record_deposit(&account.id, entered("2026-02-10"), 50_000_000, None)
        .await
        .unwrap();
    account_svc
        .record_withdrawal(&account.id, entered("2026-03-01"), 30_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.total_net_cash_input, 120_000_000);
}

// ACD-053 — total_net_cash_input is 0 for an account with no cash transactions
#[tokio::test]
async fn net_cash_input_is_zero_without_cash_transactions() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.total_net_cash_input, 0);
}

// ACD-053 — the as-of view counts only cash transactions dated on or before the date
#[tokio::test]
async fn net_cash_input_as_of_excludes_later_transactions() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2026-01-05"), 100_000_000, None)
        .await
        .unwrap();
    account_svc
        .record_deposit(&account.id, entered("2026-03-01"), 50_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2026-02-01")))
        .await
        .unwrap();
    assert_eq!(resp.total_net_cash_input, 100_000_000);
}

// MKT-035 — performance_pct is None when cost_basis is zero
#[tokio::test]
async fn holding_detail_performance_pct_is_none_when_cost_basis_zero() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // average_price = 0 → cost_basis = 0
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                0,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 50.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert!(resp.holdings[0].performance_pct.is_none());
}

// MKT-035 — performance_pct is computed correctly (5.25% = 5_250_000 micros)
#[tokio::test]
async fn holding_detail_performance_pct_computed_correctly() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // 2 units at avg 100.00 → cost_basis = 200_000_000 micros
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    // current_price = 110.00 → unrealized = 20.00 → perf = 20/200 = 10% = 10_000_000 micros
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.holdings[0].performance_pct, Some(10_000_000));
}

// MKT-033 — unrealized_pnl is Some(0) (not None) when current_price equals average_price
#[tokio::test]
async fn holding_detail_unrealized_pnl_is_zero_when_price_equals_average() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // avg_price = 100.00, qty = 2
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    // current_price == average_price → unrealized_pnl = 0
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 100.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.holdings[0].unrealized_pnl, Some(0));
}

// MKT-035 — performance_pct is Some(0) (not None) when unrealized_pnl is 0 and cost_basis nonzero
#[tokio::test]
async fn holding_detail_performance_pct_is_zero_when_unrealized_pnl_is_zero() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    // avg_price = 100.00, cost_basis = 100_000_000 micros
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    // current_price == average_price → unrealized_pnl = 0 → perf = 0%
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 100.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(resp.holdings[0].unrealized_pnl, Some(0));
    assert_eq!(resp.holdings[0].performance_pct, Some(0));
}

// MKT-040 — total_unrealized_pnl is None when no holding has a computable value
#[tokio::test]
async fn total_unrealized_pnl_is_none_when_no_qualifying_holdings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    // No holdings at all → None
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert!(resp.total_unrealized_pnl.is_none());
}

// MKT-040 — total_unrealized_pnl sums unrealized_pnl across same-currency priced active holdings
#[tokio::test]
async fn total_unrealized_pnl_sums_qualifying_holdings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    // Holding 1: EUR asset, gain 20.00
    let asset1 = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "A1".to_string(),
            reference: "A1".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset1.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset1.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    // Holding 2: USD asset (mismatch) — should NOT contribute
    let asset2 = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "A2".to_string(),
            reference: "A2".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset2.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                50_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset2.id, day("2026-01-01"), 100.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    // Only holding 1 qualifies: unrealized_pnl = 20_000_000
    assert_eq!(resp.total_unrealized_pnl, Some(20_000_000));
}

// ACD-033 — holdings sorted by asset_name ascending
#[tokio::test]
async fn holdings_sorted_by_asset_name_ascending() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    for (name, reference) in [
        ("Zebra Fund", "ZBR"),
        ("Apple Inc", "AAPL"),
        ("Microsoft", "MSFT"),
    ] {
        let asset = asset_svc
            .create_asset(CreateAssetDTO {
                kind: None,
                name: name.to_string(),
                reference: reference.to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "USD".to_string(),
                risk_level: 2,
                category_id: SYSTEM_CATEGORY_ID.to_string(),
                exchange: None,
                interest_bearing: false,
            })
            .await
            .unwrap();
        let holding_repo = SqliteHoldingRepository::new(pool.clone());
        holding_repo
            .upsert(
                Holding::new(
                    account.id.clone(),
                    asset.id,
                    crate::shared::domain::quantity::from_surface(1_000_000),
                    50_000_000,
                    0,
                    None,
                )
                .unwrap(),
            )
            .await
            .unwrap();
    }

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let names: Vec<&str> = resp
        .holdings
        .iter()
        .map(|h| h.asset_name.as_str())
        .collect();
    assert_eq!(names, vec!["Apple Inc", "Microsoft", "Zebra Fund"]);
}

// ACD-033 / ACD-046 (ADR-027) — by asset name as written, then by asset identifier.
#[test]
fn acd_033_holdings_of_one_name_come_by_asset_identifier() {
    let mut rows = vec![
        ("Twin", "id-c"),
        ("Apple", "id-z"),
        ("Twin", "id-a"),
        ("Twin", "id-b"),
    ];
    rows.sort_by(|a, b| holding_order(a.0, a.1, b.0, b.1));
    assert_eq!(
        rows,
        vec![
            ("Apple", "id-z"),
            ("Twin", "id-a"),
            ("Twin", "id-b"),
            ("Twin", "id-c")
        ]
    );
}

// CSH-093 — total_cost_basis sums non-cash holdings only.
// CSH-094 — total_global_value = cash quantity + Σ priced same-currency non-cash holdings.
// CSH-091 — cash row's cost_basis is 0 in the response (rendered blank in UI).
#[tokio::test]
async fn cash_holding_excluded_from_cost_basis_and_added_to_global_value() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "Cash + Stocks".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    // Seed the cash asset for the account currency, then a deposit so the cash
    // holding exists with a known balance (250.00 EUR in micros).
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2020-01-01"), 250_000_000, None)
        .await
        .unwrap();

    // Add a non-cash holding worth 200 EUR cost basis. No price recorded yet,
    // so it contributes 0 to the global value (CSH-094 no-fallback semantic).
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Bond".to_string(),
            reference: "BOND".to_string(),
            isin: None,
            class: AssetClass::Bonds,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    // Two active holdings: cash + bond.
    assert_eq!(resp.holdings.len(), 2);

    // CSH-091: cash row carries cost_basis = 0; bond row keeps its 200 EUR cost basis.
    let cash_row = resp
        .holdings
        .iter()
        .find(|h| h.asset_id.starts_with("system-cash-"))
        .expect("cash holding present");
    let bond_row = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == asset.id)
        .expect("bond holding present");
    assert_eq!(cash_row.cost_basis, 0, "cash holding has no cost basis");
    assert_eq!(bond_row.cost_basis, 200_000_000, "bond cost basis = 200");

    // CSH-093: total_cost_basis sums non-cash only.
    assert_eq!(
        resp.total_cost_basis, 200_000_000,
        "total_cost_basis must exclude the cash holding (CSH-093)"
    );

    // CSH-094 / PRF-022A: with no recorded price, the bond is worth its cost.
    assert_eq!(
        resp.total_global_value, 450_000_000,
        "global value = cash (250) + bond (its cost, 200) = 450"
    );
}

// CSH-090 / CSH-097 — Cash row always in the active holdings even at quantity 0
// (exempt from ACD-020's quantity > 0 filter; never placed in closed_holdings).
// Setup: deposit then withdraw the full balance so the cash holding sits at 0.
#[tokio::test]
async fn cash_holding_shown_in_active_when_quantity_is_zero() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "Cash drained".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2020-01-01"), 100_000_000, None)
        .await
        .unwrap();
    account_svc
        .record_withdrawal(&account.id, entered("2020-02-01"), 100_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let cash = resp
        .holdings
        .iter()
        .find(|h| h.asset_id.starts_with("system-cash-"))
        .expect("cash row must be present in active holdings even at quantity 0 (CSH-090)");
    assert_eq!(cash.quantity, "0");
    assert!(
        !resp
            .closed_holdings
            .iter()
            .any(|h| h.asset_id.starts_with("system-cash-")),
        "cash row must never be placed in closed_holdings (ACD-044)"
    );
}

// -------------------------------------------------------------------------
// Asset-side failure translation (gold rule coverage)
// -------------------------------------------------------------------------
//
// Each test seeds a real holding via the Sqlite-backed account_svc, then
// injects a failing asset_svc (mocked asset_repo) so the orchestrator hits
// the corresponding asset-lookup branch. Active-loop and closed-loop sites
// mirror each other but have separate coverage so both branches are exercised.

use crate::context::asset::{
    MockAssetCategoryRepository, MockAssetPriceRepository, MockAssetRepository,
};

fn failing_asset_svc(ar_setup: impl FnOnce(&mut MockAssetRepository)) -> Arc<AssetService> {
    let mut ar = MockAssetRepository::new();
    ar_setup(&mut ar);
    Arc::new(AssetService::new(
        Box::new(ar),
        Box::new(MockAssetCategoryRepository::new()),
        Box::new(MockAssetPriceRepository::new()),
    ))
}

async fn seed_account_with_active_holding(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
    real_asset_svc: &Arc<AssetService>,
) -> (String, String) {
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = real_asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();
    (account.id, asset.id)
}

async fn seed_account_with_closed_holding(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    account_svc: &Arc<AccountService>,
    real_asset_svc: &Arc<AssetService>,
) -> (String, String) {
    let account = account_svc
        .create("A".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let asset = real_asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "X".to_string(),
            reference: "X".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                0,
                50_000_000,
                0,
                Some(day("2026-01-01")),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    (account.id, asset.id)
}

// Active loop: asset-repo Err → DatabaseError
#[tokio::test]
async fn get_account_details_translates_active_loop_asset_repo_failure() {
    let pool = make_pool().await;
    let (account_svc, real_asset_svc) = setup(&pool).await;
    let (account_id, _) =
        seed_account_with_active_holding(&pool, &account_svc, &real_asset_svc).await;

    let asset_svc = failing_asset_svc(|ar| {
        ar.expect_get_by_id()
            .returning(|_| Err(anyhow::anyhow!("simulated asset repo failure")));
    });
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());

    let err = uc.get_account_details(&account_id, None).await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// Active loop: asset-repo Ok(None) (FK integrity violation) → DatabaseError
#[tokio::test]
async fn get_account_details_translates_active_loop_missing_asset() {
    let pool = make_pool().await;
    let (account_svc, real_asset_svc) = setup(&pool).await;
    let (account_id, _) =
        seed_account_with_active_holding(&pool, &account_svc, &real_asset_svc).await;

    let asset_svc = failing_asset_svc(|ar| {
        ar.expect_get_by_id().returning(|_| Ok(None));
    });
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());

    let err = uc.get_account_details(&account_id, None).await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// Closed loop: asset-repo Err → DatabaseError
#[tokio::test]
async fn get_account_details_translates_closed_loop_asset_repo_failure() {
    let pool = make_pool().await;
    let (account_svc, real_asset_svc) = setup(&pool).await;
    let (account_id, _) =
        seed_account_with_closed_holding(&pool, &account_svc, &real_asset_svc).await;

    let asset_svc = failing_asset_svc(|ar| {
        ar.expect_get_by_id()
            .returning(|_| Err(anyhow::anyhow!("simulated asset repo failure")));
    });
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());

    let err = uc.get_account_details(&account_id, None).await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// Closed loop: asset-repo Ok(None) (FK integrity violation) → DatabaseError
#[tokio::test]
async fn get_account_details_translates_closed_loop_missing_asset() {
    let pool = make_pool().await;
    let (account_svc, real_asset_svc) = setup(&pool).await;
    let (account_id, _) =
        seed_account_with_closed_holding(&pool, &account_svc, &real_asset_svc).await;

    let asset_svc = failing_asset_svc(|ar| {
        ar.expect_get_by_id().returning(|_| Ok(None));
    });
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());

    let err = uc.get_account_details(&account_id, None).await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// FXR multi-currency valuation lift (FXR-030–035/040/041)
// -------------------------------------------------------------------------
//
// Setup:
//   account currency = EUR
//   asset currency   = USD
//   quantity         = 2_000_000  (2.0 units)
//   average_price    = 100_000_000 (100.00 EUR — cost basis in account currency)
//   current_price    = 110_000_000 (110.00 USD — asset's market price in USD)
//   rate (USD→EUR)   = 1_080_000   (1.08 EUR per USD)
//
// Conversion formula (FXR-030):
//   converted_current_price = (110_000_000 as i128 * 1_080_000 as i128 / 1_000_000) as i64
//                           = 118_800_000 (118.80 EUR)
//
// unrealized_pnl (FXR-031):
//   (converted_current_price - average_price) × quantity / MICRO
//   = (118_800_000 - 100_000_000) × 2_000_000 / 1_000_000
//   = 18_800_000 × 2 = 37_600_000 (37.60 EUR)
//
// cost_basis (ACD-023):
//   quantity × average_price / QUANTITY_UNIT = 2_000_000 × 100_000_000 / 1_000_000 = 200_000_000
//
// performance_pct (FXR-032):
//   unrealized_pnl × 100_000_000 / cost_basis
//   = 37_600_000 × 100_000_000 / 200_000_000 = 18_800_000  (18.80%)
//
// total_return_pct (FXR-033, dividends_received=0):
//   (37_600_000 + 0) × 100_000_000 / 200_000_000 = 18_800_000  (18.80%)
//
// total_global_value contribution (FXR-041):
//   quantity × converted_current_price / MICRO
//   = 2_000_000 × 118_800_000 / 1_000_000 = 237_600_000

use crate::context::currency::{
    application::service::CurrencyService,
    domain::{MockCurrencyPairRepository, MockCurrencyRateRepository},
};

fn make_currency_service_with_fixed_rate(rate_micros: i64) -> Arc<CurrencyService> {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(move |_, _, _| {
            Ok(Some(
                crate::context::currency::domain::CurrencyRate::from_storage(
                    "USD".to_string(),
                    "EUR".to_string(),
                    day("2026-01-01"),
                    rate_micros,
                    crate::context::currency::domain::CurrencyRateSource::Manual,
                ),
            ))
        });
    Arc::new(CurrencyService::new(
        Box::new(pair_repo),
        Box::new(rate_repo),
    ))
}

fn make_currency_service_with_no_rate() -> Arc<CurrencyService> {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .times(0..)
        .returning(|_, _, _| Ok(None));
    Arc::new(CurrencyService::new(
        Box::new(pair_repo),
        Box::new(rate_repo),
    ))
}

// FXR-030/031/032/033/041 — FOREIGN holding WITH a resolvable rate: unrealized_pnl,
// performance_pct, total_return_pct are Some and use the converted price; the
// converted market value is included in total_global_value and total_unrealized_pnl.
#[tokio::test]
async fn foreign_holding_with_rate_computes_converted_pnl_and_global_value() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    // EUR account
    let account = account_svc
        .create(
            "FX Test".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    // USD-denominated asset
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "US Stock".to_string(),
            reference: "USX".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // 2 units, avg_price = 100.00 EUR (cost basis already in account currency)
    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    // current_price = 110.00 USD
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let currency_svc = make_currency_service_with_fixed_rate(1_080_000);
    let uc = AccountDetailsUseCase::new(account_svc, asset_svc, currency_svc);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    assert_eq!(resp.holdings.len(), 1);
    let holding = &resp.holdings[0];

    // FXR-031 — unrealized_pnl = Some(37_600_000)
    assert_eq!(
        holding.unrealized_pnl,
        Some(37_600_000),
        "unrealized_pnl mismatch; got {:?}",
        holding.unrealized_pnl
    );

    // FXR-032 — performance_pct = Some(18_800_000)
    assert_eq!(
        holding.performance_pct,
        Some(18_800_000),
        "performance_pct mismatch; got {:?}",
        holding.performance_pct
    );

    // FXR-033 — total_return_pct = Some(18_800_000) (dividends_received = 0)
    assert_eq!(
        holding.total_return_pct,
        Some(18_800_000),
        "total_return_pct mismatch; got {:?}",
        holding.total_return_pct
    );

    // FXR-041 — total_global_value includes converted market value
    assert_eq!(
        resp.total_global_value, 237_600_000,
        "total_global_value mismatch; got {}",
        resp.total_global_value
    );

    // FXR-040 — total_unrealized_pnl includes converted holding
    assert_eq!(
        resp.total_unrealized_pnl,
        Some(37_600_000),
        "total_unrealized_pnl mismatch; got {:?}",
        resp.total_unrealized_pnl
    );

    // FXR-090 — fx_rate_date carries the date of the rate used for conversion.
    assert_eq!(
        holding.fx_rate_date,
        Some(day("2026-01-01")),
        "fx_rate_date mismatch; got {:?}",
        holding.fx_rate_date
    );
}

// FXR-034 — FOREIGN holding with NO resolvable rate: unrealized_pnl/performance_pct/
// total_return_pct stay None; total_global_value counts its cost.
#[tokio::test]
async fn fxr_034_foreign_holding_without_rate_has_no_pnl_and_counts_at_cost() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "No FX Rate".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "US Stock".to_string(),
            reference: "USX".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    let currency_svc = make_currency_service_with_no_rate();
    let uc = AccountDetailsUseCase::new(account_svc, asset_svc, currency_svc);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let holding = &resp.holdings[0];
    assert!(
        holding.unrealized_pnl.is_none(),
        "unrealized_pnl must be None when no rate; got {:?}",
        holding.unrealized_pnl
    );
    assert!(
        holding.performance_pct.is_none(),
        "performance_pct must be None when no rate; got {:?}",
        holding.performance_pct
    );
    assert!(
        holding.total_return_pct.is_none(),
        "total_return_pct must be None when no rate; got {:?}",
        holding.total_return_pct
    );
    assert_eq!(
        resp.total_global_value, 200_000_000,
        "total_global_value must count the cost when no rate for foreign holding"
    );
    assert!(
        resp.total_unrealized_pnl.is_none(),
        "total_unrealized_pnl must be None when no qualifying holding; got {:?}",
        resp.total_unrealized_pnl
    );
    // FXR-090 — no usable rate → no FX date, so no staleness label is shown.
    assert!(
        holding.fx_rate_date.is_none(),
        "fx_rate_date must be None when no rate; got {:?}",
        holding.fx_rate_date
    );
}

// Regression guard — SAME-currency holding behaviour is unchanged after the FXR lift.
// EUR account, EUR asset, price 110.00, avg_price 100.00, qty 2 → same as pre-FXR.
#[tokio::test]
async fn same_currency_holding_behaviour_unchanged_after_fxr_lift() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;

    let account = account_svc
        .create(
            "Same CCY".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "EUR Bond".to_string(),
            reference: "EURBND".to_string(),
            isin: None,
            class: AssetClass::Bonds,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    SqliteHoldingRepository::new(pool.clone())
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(2_000_000),
                100_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    // current_price = 110.00 EUR → unrealized_pnl = (110 - 100) × 2 = 20.00 EUR
    asset_svc
        .record_asset_price(&asset.id, day("2026-01-01"), 110.0)
        .await
        .unwrap();

    // The currency service mock expects 0 calls for same-currency holdings.
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    rate_repo
        .expect_latest_rate_on_or_before()
        .times(0)
        .returning(|_, _, _| Ok(None));
    let currency_svc = Arc::new(CurrencyService::new(
        Box::new(pair_repo),
        Box::new(rate_repo),
    ));

    let uc = AccountDetailsUseCase::new(account_svc, asset_svc, currency_svc);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();

    let holding = &resp.holdings[0];
    assert_eq!(holding.unrealized_pnl, Some(20_000_000));
    assert_eq!(holding.performance_pct, Some(10_000_000));
    assert_eq!(holding.total_return_pct, Some(10_000_000));
    assert_eq!(resp.total_global_value, 220_000_000);
    assert_eq!(resp.total_unrealized_pnl, Some(20_000_000));
    // FXR-090 — a same-currency holding has no FX conversion, so no FX date.
    assert!(
        holding.fx_rate_date.is_none(),
        "same-currency must have no fx_rate_date"
    );
}

// -------------------------------------------------------------------------
// As-of view (Some(date)) — read-only reconstruction on a past date
// -------------------------------------------------------------------------

async fn make_stock(asset_svc: &AssetService, name: &str, currency: &str) -> String {
    asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: name.to_string(),
            reference: name.to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: currency.to_string(),
            risk_level: 3,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap()
        .id
}

// A future as-of date is rejected with DateInFuture.
#[tokio::test]
async fn as_of_future_date_returns_date_in_future() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let err = uc
        .get_account_details("any-id", Some(day("2999-12-31")))
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DateInFuture), "got: {err:?}");
}

// A holding opened AFTER the as-of date is excluded; one opened before is
// reconstructed with the as-of quantity + VWAP and priced (carry-forward) as
// of the date, alongside the cash row at its as-of balance.
#[tokio::test]
async fn as_of_reconstructs_holdings_excluding_later_openings() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();

    let early = make_stock(&asset_svc, "Early", "EUR").await;
    let late = make_stock(&asset_svc, "Late", "EUR").await;
    // Early: buy 2 @ 100 on 2024-02-01 (cost 200).
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: early.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Late: buy 5 @ 50 on 2024-08-01 — after the as-of date.
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: late.clone(),
                date: entered("2024-08-01"),
                quantity: from_surface(5_000_000),
                unit_price: 50_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Price for Early: 120 on 2024-03-01 (carry-forward to the as-of date).
    asset_svc
        .record_asset_price(&early, day("2024-03-01"), 120.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();

    // "Late" excluded; "Early" and cash present.
    assert!(
        resp.holdings.iter().all(|h| h.asset_name != "Late"),
        "Late opened after the date must be excluded"
    );
    let early_row = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "Early")
        .expect("Early present");
    assert_eq!(early_row.quantity, "2");
    assert_eq!(early_row.average_price, 100_000_000);
    assert_eq!(early_row.cost_basis, 200_000_000);
    assert_eq!(early_row.current_price, Some(120_000_000));
    assert_eq!(early_row.current_price_date, Some(day("2024-03-01")));
    // Same-currency: unrealized = (120-100) × 2 = 40; market value (in global) = 240.
    assert_eq!(early_row.unrealized_pnl, Some(40_000_000));

    let cash = resp
        .holdings
        .iter()
        .find(|h| is_cash_asset(&h.asset_id))
        .expect("cash row present");
    // Cash on the date = 1000 deposit − 200 buy = 800.
    assert_eq!(cash.quantity, "800");

    assert_eq!(resp.total_cost_basis, 200_000_000);
    // Global value = 240 (Early) + 800 (cash) = 1040.
    assert_eq!(resp.total_global_value, 1_040_000_000);
}

// ACD-052 / FEE-074 — the as-of view carries market_value for priced holdings
// (and the cash row) but never a fee rate, even when an active schedule exists.
#[tokio::test]
async fn as_of_view_carries_market_value_but_no_fee_rate() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Fund", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, day("2024-03-01"), 120.0)
        .await
        .unwrap();
    // Active schedule on the same asset — must NOT surface in the as-of view.
    schedules(&pool, &account_svc)
        .create_fee_schedule(
            &account.id,
            stock.clone(),
            1_500_000,
            crate::context::fee_schedule::FeeFrequency::Annually,
            day("2026-01-01"),
            None,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate())
            .with_fee_schedules(fee_schedules(&pool));
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();

    let fund = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "Fund")
        .expect("Fund present");
    // Same-currency: market value = 120 × 2 = 240.
    assert_eq!(fund.market_value, 240_000_000);
    assert_eq!(fund.fee_rate_percent_micros, None);
    let cash = resp
        .holdings
        .iter()
        .find(|h| is_cash_asset(&h.asset_id))
        .expect("cash row present");
    // Cash market value is its balance: 1000 deposit − 200 buy = 800.
    assert_eq!(cash.market_value, 800_000_000);
    assert_eq!(cash.fee_rate_percent_micros, None);
}

// A partial sell BEFORE the as-of date lowers quantity but preserves VWAP,
// and the realized P&L from that sell is reflected as of the date.
#[tokio::test]
async fn as_of_partial_sell_before_date_preserves_vwap_and_realizes_pnl() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Stock", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(4_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Sell 1 @ 150 on 2024-03-01 — before the as-of date. Realized = 150 − 100 = 50.
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-03-01"),
                quantity: from_surface(1_000_000),
                unit_price: 150_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "Stock")
        .expect("Stock present");
    assert_eq!(row.quantity, "3", "4 bought − 1 sold = 3");
    assert_eq!(
        row.average_price, 100_000_000,
        "VWAP preserved across the sell"
    );
    assert_eq!(row.realized_pnl, 50_000_000, "realized = (150 − 100) × 1");
    assert_eq!(resp.total_realized_pnl, 50_000_000);
}

// A foreign holding is valued using the FX rate as of the date.
#[tokio::test]
async fn as_of_foreign_holding_valued_with_fx_rate() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "US Co", "USD").await;
    // 2 units, avg 100.00 EUR (cost basis already in account currency).
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, day("2024-03-01"), 110.0)
        .await
        .unwrap();

    let uc = AccountDetailsUseCase::new(
        account_svc,
        asset_svc,
        make_currency_service_with_fixed_rate(1_080_000),
    );
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "US Co")
        .expect("US Co present");
    // converted_price = 110 × 1.08 = 118.8; unrealized = (118.8 − 100) × 2 = 37.6.
    assert_eq!(row.current_price, Some(110_000_000));
    assert_eq!(row.unrealized_pnl, Some(37_600_000));
    assert_eq!(row.fx_rate_date, Some(day("2026-01-01")));
    // Global value = converted market value (2 × 118.8 = 237.6) + cash 800.
    assert_eq!(resp.total_global_value, 237_600_000 + 800_000_000);
}

// An asset fully sold BEFORE the as-of date appears as a closed holding (qty 0,
// last_sold_date set), carrying its realized P&L as of the date.
#[tokio::test]
async fn as_of_fully_sold_before_date_is_closed_holding() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Gone Co", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Sell all 2 @ 130 on 2024-03-01 → realized = (130 − 100) × 2 = 60.
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-03-01"),
                quantity: from_surface(2_000_000),
                unit_price: 130_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    assert!(
        resp.holdings.iter().all(|h| h.asset_name != "Gone Co"),
        "fully-sold asset must not be an active holding"
    );
    let closed = resp
        .closed_holdings
        .iter()
        .find(|h| h.asset_name == "Gone Co")
        .expect("Gone Co present in closed holdings");
    assert_eq!(closed.realized_pnl, 60_000_000);
    assert_eq!(closed.last_sold_date, day("2024-03-01"));
    assert_eq!(resp.total_realized_pnl, 60_000_000);
}

// A sell AFTER the as-of date does not appear: the asset reconstructs to its
// pre-sell quantity and is an active holding with no realized P&L on the date.
#[tokio::test]
async fn as_of_excludes_sells_after_the_date() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Hold Co", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(3_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Sell on 2024-09-01 — after the as-of date, so excluded.
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-09-01"),
                quantity: from_surface(1_000_000),
                unit_price: 150_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "Hold Co")
        .expect("Hold Co present");
    assert_eq!(row.quantity, "3", "pre-sell quantity on the date");
    assert_eq!(
        row.realized_pnl, 0,
        "later sell not realized as of the date"
    );
    assert_eq!(resp.total_realized_pnl, 0);
}

// ACD-050/053, DIV-070 — the as-of view counts what is dated on the day itself: a
// deposit less a withdrawal, a position first bought that day, its dividend. A
// position sold before the day counts among the holdings as a closed one, and the
// day asked for may be today.
#[tokio::test]
async fn as_of_counts_what_is_dated_on_the_day_itself() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let sold = make_stock(&asset_svc, "Sold Co", "EUR").await;
    for (date, sell) in [("2024-02-01", false), ("2024-03-01", true)] {
        let trade = if sell {
            account_svc
                .sell_holding(
                    &account.id,
                    TradeOp {
                        asset_id: sold.clone(),
                        date: entered(date),
                        quantity: from_surface(1_000_000),
                        unit_price: 12_000_000,
                        exchange_rate: 1_000_000,
                        fees: 0,
                        total_amount: None,
                        note: None,
                    },
                )
                .await
        } else {
            account_svc
                .buy_holding(
                    &account.id,
                    TradeOp {
                        asset_id: sold.clone(),
                        date: entered(date),
                        quantity: from_surface(1_000_000),
                        unit_price: 10_000_000,
                        exchange_rate: 1_000_000,
                        fees: 0,
                        total_amount: None,
                        note: None,
                    },
                )
                .await
        };
        trade.unwrap();
    }
    let on = "2024-06-01";
    let bought = make_stock(&asset_svc, "Bought Co", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: bought.clone(),
                date: entered(on),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    account_svc
        .record_dividend(
            &account.id,
            bought.clone(),
            PaymentTerms::new(entered(on), 3_000_000, PaidIn::new("EUR", 1_000_000), None),
        )
        .await
        .unwrap();
    account_svc
        .record_withdrawal(&account.id, entered(on), 50_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day(on)))
        .await
        .unwrap();

    assert_eq!(resp.total_net_cash_input, 950_000_000);
    assert_eq!(resp.total_dividends_received, 3_000_000);
    let position = resp
        .holdings
        .iter()
        .find(|holding| holding.asset_id == bought)
        .expect("a position bought on the day is held on the day");
    assert_eq!(position.quantity, "2");
    assert_eq!(resp.closed_holdings.len(), 1);
    assert_eq!(resp.holdings.len(), 2);
    assert_eq!(resp.total_holding_count, 3);
    assert_eq!(
        resp.total_holding_count,
        (resp.holdings.len() + resp.closed_holdings.len()) as i64
    );
    // Cash once: 1 000 − 10 + 12 − 200 + 3 − 50.
    let cash: Vec<&str> = resp
        .holdings
        .iter()
        .filter(|holding| is_cash_asset(&holding.asset_id))
        .map(|holding| holding.quantity.as_str())
        .collect();
    assert_eq!(cash, vec!["755"]);

    let today = jiff::ZonedDateTime::now().date().to_string();
    assert!(uc
        .get_account_details(&account.id, Some(day(&today)))
        .await
        .is_ok());
}

// MKT-035 — a position that cost nothing has a value and no return to state: there
// is no cost to divide by.
#[tokio::test]
async fn as_of_states_no_return_for_a_position_that_cost_nothing() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let gift = make_stock(&asset_svc, "Gift Co", "EUR").await;
    account_svc
        .open_holding(
            &account.id,
            gift.clone(),
            entered("2024-01-01"),
            from_surface(1_000_000),
            0,
            1_000_000,
        )
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&gift, day("2024-01-01"), 50.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let held = resp.holdings.iter().find(|h| h.asset_id == gift).unwrap();
    assert_eq!(held.current_value, Some(50_000_000));
    assert_eq!(held.performance_pct, None);
    assert_eq!(held.total_return_pct, None);
}

// CSH-090 — an account whose cash is back to nothing on the day keeps its cash line, at 0,
// as the live view does (#882).
#[tokio::test]
async fn as_of_keeps_the_cash_line_when_the_balance_is_nothing() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 100_000_000, None)
        .await
        .unwrap();
    account_svc
        .record_withdrawal(&account.id, entered("2024-02-01"), 100_000_000, None)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-03-01")))
        .await
        .unwrap();
    assert_eq!(resp.holdings.len(), 1);
    assert_eq!(resp.holdings[0].asset_id, "system-cash-eur");
    assert_eq!(resp.holdings[0].quantity, "0");
    assert_eq!(resp.total_global_value, 0);
}

// CSH-094 — with no Cash Asset and nothing in cash the as-of view has no cash line and
// no error.
#[tokio::test]
async fn as_of_has_no_cash_line_without_a_cash_asset() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-03-01")))
        .await
        .unwrap();
    assert!(resp.holdings.is_empty());
    assert_eq!(resp.total_global_value, 0);
}

// DIV-070/073 — a dividend dated AFTER the as-of date is excluded from both
// the holding's dividends_received and the account-level total.
#[tokio::test]
async fn as_of_excludes_dividends_after_the_date() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 1_000_000_000, None)
        .await
        .unwrap();
    let stock = make_stock(&asset_svc, "Payer Co", "EUR").await;
    account_svc
        .buy_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(2_000_000),
                unit_price: 100_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
    // Dividend on 2024-09-01 — after the as-of date, so excluded.
    account_svc
        .record_dividend(
            &account.id,
            stock.clone(),
            PaymentTerms::new(
                entered("2024-09-01"),
                3_000_000,
                PaidIn::new("EUR", 1_000_000),
                None,
            ),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_name == "Payer Co")
        .expect("Payer Co present");
    assert_eq!(
        row.dividends_received, 0,
        "later dividend not credited as of the date"
    );
    assert_eq!(resp.total_dividends_received, 0);
}

// -------------------------------------------------------------------------
// FEE-052/053/054/072/073 — management_fees aggregation in HoldingDetail
// and AccountDetailsResponse
// -------------------------------------------------------------------------

// FEE-052/053 — HoldingDetail.management_fees is 0 when no management fee
// transactions have been recorded for the (account, asset) pair.
#[tokio::test]
async fn fee_052_holding_detail_management_fees_is_zero_when_no_fees() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "FEE Zero Acct".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "No Fee Stock".to_string(),
            reference: "NFS".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    let holding_repo = SqliteHoldingRepository::new(pool.clone());
    holding_repo
        .upsert(
            Holding::new(
                account.id.clone(),
                asset.id.clone(),
                crate::shared::domain::quantity::from_surface(1_000_000),
                50_000_000,
                0,
                None,
            )
            .unwrap(),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "NFS")
        .expect("holding present");
    assert_eq!(
        row.management_fees, 0,
        "management_fees must be 0 when no fee transactions recorded"
    );
}

// FEE-072/073 — AccountDetailsResponse.total_management_fees is 0 when no
// management fee transactions have been recorded for the account.
#[tokio::test]
async fn fee_072_total_management_fees_is_zero_when_no_fees() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "FEE Total Zero".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    assert_eq!(
        resp.total_management_fees, 0,
        "total_management_fees must be 0 when no fees recorded"
    );
}

// FEE-053/054 — HoldingDetail.management_fees equals Σ(qty_removed × price_as_of(date))
// for each ManagementFee transaction recorded for the (account, asset) pair.
#[tokio::test]
async fn fee_053_holding_detail_management_fees_sums_fee_value() {
    // This test will fail until the FEE-051 aggregation logic is implemented.
    // The stub returns management_fees = 0 for all holdings; the assertion
    // below expects a non-zero value — establishing the red baseline.
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "FEE Aggregate".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "Fee Stock".to_string(),
            reference: "FEES".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Seed: buy 100 units @ 10, then a management fee that removed 1 unit.
    // The fee value = 1 × 10 = 10_000_000 micros.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 10_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp { asset_id: asset.id.clone(), date: entered("2024-01-01"), quantity: from_surface(100_000_000), unit_price: // 100 units
            10_000_000, exchange_rate: // 10.00
            1_000_000, fees: 0, total_amount: None, note: None },
        )
        .await
        .unwrap();

    // Record a management fee that removes 1 unit (1_000_000 micro-units).
    account_svc
        .record_management_fee(
            &account.id,
            asset.id.clone(),
            entered("2024-06-30"),
            1_000_000, // 1%
            None,
        )
        .await
        .unwrap();

    // FEE-051/054 — value the fee at a recorded carry-forward price (10.00) on its date.
    asset_svc
        .record_asset_price(&asset.id, day("2024-06-30"), 10.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "FEES")
        .expect("fee stock holding present");

    // FEE-052/053 — management_fees = qty_removed × carry-forward price as of the fee date.
    // qty_removed = floor(100 × 1%) = 1 unit = 1_000_000 micro-units; price = 10.00 = 10_000_000.
    // Expected fee value = 1_000_000 × 10_000_000 / 1_000_000 = 10_000_000 micros.
    assert_eq!(
        row.management_fees, 10_000_000,
        "management_fees must equal qty_removed × price_as_of (FEE-053), got: {}",
        row.management_fees
    );
}

// FEE-073 — for a charged asset whose currency differs from the account currency, the
// Management Fees figure converts each deduction's fee value to the account currency via
// the FXR rate as-of the deduction date (FXR-042).
#[tokio::test]
async fn fee_073_management_fees_converts_foreign_currency_via_fxr() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    // EUR account.
    let account = account_svc
        .create(
            "FEE FX Acct".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    // USD-denominated asset (currency differs from the account currency).
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "US Fee Stock".to_string(),
            reference: "USFEE".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Buy 100 units, then a 1% management fee removing 1 unit.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 10_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp { asset_id: asset.id.clone(), date: entered("2024-01-01"), quantity: from_surface(100_000_000), unit_price: // 100 units
            10_000_000, exchange_rate: // 10.00
            1_000_000, fees: 0, total_amount: None, note: None },
        )
        .await
        .unwrap();
    account_svc
        .record_management_fee(
            &account.id,
            asset.id.clone(),
            entered("2024-06-30"),
            1_000_000, // 1% → removes 1 unit (1_000_000 micro-units)
            None,
        )
        .await
        .unwrap();
    // FEE-051 — value the fee at the recorded carry-forward price (10.00 USD) on its date.
    asset_svc
        .record_asset_price(&asset.id, day("2024-06-30"), 10.0)
        .await
        .unwrap();

    // USD→EUR = 1.08 as of the deduction date.
    let currency_svc = make_currency_service_with_fixed_rate(1_080_000);
    let uc = AccountDetailsUseCase::new(account_svc, asset_svc, currency_svc);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "USFEE")
        .expect("foreign fee stock holding present");

    // FEE-073 — value_asset_ccy = 1 unit × 10.00 USD = 10_000_000; converted = ×1.08 = 10_800_000 EUR.
    assert_eq!(
        row.management_fees, 10_800_000,
        "management_fees must be converted to account currency via FXR (FEE-073), got: {}",
        row.management_fees
    );
    assert_eq!(
        resp.total_management_fees, 10_800_000,
        "total_management_fees must equal the converted per-holding figure (FEE-073)"
    );
}

// FEE-054 — if no market price is recorded on or before a deduction's date,
// that deduction contributes 0 to the Management Fees figure (valuation
// degrades to 0), while the quantity removal itself still happens.
#[tokio::test]
async fn fee_054_management_fees_is_zero_when_no_price_but_quantity_still_reduced() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "FEE-054".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "No Price Stock".to_string(),
            reference: "NOPX".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Buy 100 units @ 10, then a 1% management fee removing 1 unit.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 10_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp { asset_id: asset.id.clone(), date: entered("2024-01-01"), quantity: from_surface(100_000_000), unit_price: // 100 units
            10_000_000, exchange_rate: // 10.00
            1_000_000, fees: 0, total_amount: None, note: None },
        )
        .await
        .unwrap();
    account_svc
        .record_management_fee(
            &account.id,
            asset.id.clone(),
            entered("2024-06-30"),
            1_000_000, // 1% → removes 1 unit (1_000_000 micro-units)
            None,
        )
        .await
        .unwrap();
    // Deliberately record NO asset price → no qualifying price on/before the fee date.

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let row = resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "NOPX")
        .expect("holding present");

    // FEE-054 — no price ⇒ the deduction contributes 0 to Management Fees.
    assert_eq!(
        row.management_fees, 0,
        "management_fees must be 0 when no price is recorded on/before the fee date (FEE-054)"
    );
    assert_eq!(
        resp.total_management_fees, 0,
        "total_management_fees must be 0 when no qualifying price exists (FEE-054)"
    );
    // FEE-054 — the quantity removal itself is unaffected: 100 − 1 = 99 units.
    assert_eq!(
        row.quantity, "99",
        "the share removal still happens even with no price (FEE-054)"
    );
}

// FEE-072 — the as-of Management Fees figure only includes deductions dated on
// or before the as-of date; a later deduction is excluded.
#[tokio::test]
async fn fee_072_management_fees_excludes_deductions_after_as_of() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = account_svc
        .create(
            "FEE-072".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&account_svc, &account).await;
    let asset = asset_svc
        .create_asset(CreateAssetDTO {
            kind: None,
            name: "As-Of Fee Stock".to_string(),
            reference: "AOFEE".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "EUR".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap();

    // Buy 100 units @ 10.
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    account_svc
        .record_deposit(&account.id, entered("2024-01-01"), 10_000_000_000, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            &account.id,
            TradeOp { asset_id: asset.id.clone(), date: entered("2024-01-01"), quantity: from_surface(100_000_000), unit_price: // 100 units
            10_000_000, exchange_rate: // 10.00
            1_000_000, fees: 0, total_amount: None, note: None },
        )
        .await
        .unwrap();

    // First fee on 2024-06-30 — removes floor(100 × 1%) = 1 unit.
    account_svc
        .record_management_fee(
            &account.id,
            asset.id.clone(),
            entered("2024-06-30"),
            1_000_000,
            None,
        )
        .await
        .unwrap();
    // Second fee on 2024-09-30 — removes floor(99 × 1%) = 0.99 unit = 990_000 micro-units.
    account_svc
        .record_management_fee(
            &account.id,
            asset.id.clone(),
            entered("2024-09-30"),
            1_000_000,
            None,
        )
        .await
        .unwrap();
    // Value both deductions at the recorded carry-forward price (10.00) on their dates.
    asset_svc
        .record_asset_price(&asset.id, day("2024-06-30"), 10.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&asset.id, day("2024-09-30"), 10.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());

    // As-of 2024-07-01: only the 2024-06-30 deduction counts.
    // Its fee value = 1 unit × 10.00 = 10_000_000 micros.
    let as_of_resp = uc
        .get_account_details(&account.id, Some(day("2024-07-01")))
        .await
        .unwrap();
    let as_of_row = as_of_resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "AOFEE")
        .expect("holding present in as-of view");
    assert_eq!(
        as_of_row.management_fees, 10_000_000,
        "as-of Management Fees must include only deductions dated ≤ the as-of date (FEE-072)"
    );
    // FEE-053 — the account's total counts the same deductions (#864).
    assert_eq!(as_of_resp.total_management_fees, 10_000_000);

    // Live view (no cutoff): BOTH deductions count.
    // 1 unit × 10.00 + 0.99 unit × 10.00 = 10_000_000 + 9_900_000 = 19_900_000.
    let live_resp = uc.get_account_details(&account.id, None).await.unwrap();
    let live_row = live_resp
        .holdings
        .iter()
        .find(|h| h.asset_reference == "AOFEE")
        .expect("holding present in live view");
    assert_eq!(
        live_row.management_fees, 19_900_000,
        "without a cutoff both deductions count — confirming the as-of filter excluded the later one (FEE-072)"
    );
    assert_eq!(live_resp.total_management_fees, 19_900_000);
}

// ── ACD-054–057 — windowed position performance ──────────────────────────

fn iso(date: Date) -> String {
    date.to_string()
}

async fn make_eur_account(account_svc: &AccountService) -> Account {
    account_svc
        .create(
            "Windowed".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap()
}

/// Deposits the exact purchase amount and buys `quantity` units at
/// `unit_price` (1:1 FX, no fees) on `date`, so the cash leg is fully funded.
async fn deposit_and_buy(
    account_svc: &AccountService,
    account_id: &str,
    asset_id: &str,
    date: &str,
    quantity: i64,
    unit_price: i64,
) {
    let total_amount = (quantity as i128 * unit_price as i128 / 1_000_000) as i64;
    account_svc
        .record_deposit(account_id, entered(date), total_amount, None)
        .await
        .unwrap();
    account_svc
        .buy_holding(
            account_id,
            TradeOp {
                asset_id: asset_id.to_string(),
                date: entered(date),
                quantity: from_surface(quantity),
                unit_price,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();
}

/// A currency service whose USD→EUR rate resolves only when queried for the
/// exact `date` — every other as-of date has no usable rate (FXR-034).
fn make_currency_service_with_rate_only_on(date: String, rate_micros: i64) -> Arc<CurrencyService> {
    let pair_repo = MockCurrencyPairRepository::new();
    let mut rate_repo = MockCurrencyRateRepository::new();
    let date = day(&date);
    rate_repo
        .expect_latest_rate_on_or_before()
        .returning(move |_, _, as_of| {
            if as_of == date {
                Ok(Some(
                    crate::context::currency::domain::CurrencyRate::from_storage(
                        "USD".to_string(),
                        "EUR".to_string(),
                        date,
                        rate_micros,
                        crate::context::currency::domain::CurrencyRateSource::Manual,
                    ),
                ))
            } else {
                Ok(None)
            }
        });
    Arc::new(CurrencyService::new(
        Box::new(pair_repo),
        Box::new(rate_repo),
    ))
}

// ACD-055/056 — a position held unchanged through the whole 1y window is a
// pure price return: no flows, pct = (end − start) / start.
#[tokio::test]
async fn period_performance_purchase_before_window_is_pure_price_return() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(500)),
        1_000_000,
        100_000_000,
    )
    .await;
    // 100.00 carries forward into the 1y window start; 110.00 is today's value.
    asset_svc
        .record_asset_price(&stock, today - jiff::Span::new().days(400), 100.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, today, 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    // start 100.00 → end 110.00 with no window flows: 10.00%.
    assert_eq!(holding.period_performance.one_year, Some(10_000_000));
}

// ACD-057 / TODO-084 — a window that opens before the position was held has no figure:
// the since-start return covers the holding's whole life. A position bought a few
// days ago and priced low reads no 1-year or 5-year return (gh245: −19 800 %).
#[tokio::test]
async fn acd_057_a_window_opening_before_the_position_was_held_has_no_figure() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(9)),
        1_000_000,
        100_000_000,
    )
    .await;
    asset_svc
        .record_asset_price(&stock, today, 1.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    assert_eq!(holding.period_performance.one_year, None);
    assert_eq!(holding.period_performance.five_years, None);
    assert_eq!(holding.period_performance.ten_years, None);
    assert!(
        holding.performance_pct.is_some(),
        "the since-start figure stays"
    );
}

// ACD-056 — a sell inside the window is a negative external flow: the
// proceeds leave the position and shrink the Dietz denominator.
#[tokio::test]
async fn period_performance_sell_inside_window_reduces_denominator() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(500)),
        2_000_000,
        100_000_000,
    )
    .await;
    asset_svc
        .record_asset_price(&stock, today - jiff::Span::new().days(400), 100.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, today, 110.0)
        .await
        .unwrap();
    // Sell 1 unit @ 110.00 on the first flow day → full-weight −110.00 flow.
    let first_flow_day = PeriodWindowStarts::ending_at(today)
        .one_year
        .tomorrow()
        .unwrap();
    account_svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: stock.clone(),
                date: entered(&iso(first_flow_day)),
                quantity: from_surface(1_000_000),
                unit_price: 110_000_000,
                exchange_rate: 1_000_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    // start 200.00, flow −110.00 → denominator 90.00; end 110.00 →
    // gain = 110 − 200 + 110 = 20.00 → 22.222222% truncated.
    assert_eq!(holding.period_performance.one_year, Some(22_222_222));
}

// ACD-056 — dividends received inside the window add to the gain but are not
// external flows: the denominator stays the start value (DIV-071 semantics).
#[tokio::test]
async fn period_performance_dividend_adds_to_gain() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(500)),
        1_000_000,
        100_000_000,
    )
    .await;
    // Flat price across the window → the dividend is the only gain.
    asset_svc
        .record_asset_price(&stock, today - jiff::Span::new().days(400), 100.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, today, 100.0)
        .await
        .unwrap();
    account_svc
        .record_dividend(
            &account.id,
            stock.clone(),
            PaymentTerms::new(
                entered(&iso(today - jiff::Span::new().days(30))),
                5_000_000,
                PaidIn::new("EUR", 1_000_000),
                None,
            ),
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    // gain = 0 price move + 5.00 dividend over a 100.00 start → 5.00%.
    assert_eq!(holding.period_performance.one_year, Some(5_000_000));
}

// ACD-057 — a position held at the window start with no recorded price on or
// before it cannot value its baseline: the window is None even though today's
// market value exists.
#[tokio::test]
async fn period_performance_none_when_no_price_at_window_start() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(500)),
        1_000_000,
        100_000_000,
    )
    .await;
    // The only recorded price is today's — nothing carries into the window start.
    asset_svc
        .record_asset_price(&stock, today, 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    assert_eq!(holding.market_value, 110_000_000);
    assert_eq!(holding.period_performance.one_year, None);
}

// ACD-057 / FXR-034 — a foreign position with a usable rate today but none at
// the window start cannot value its baseline: the window is None while
// today's market value converts fine.
#[tokio::test]
async fn period_performance_none_when_no_fx_rate_at_window_start() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed US Stock", "USD").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(today - jiff::Span::new().days(500)),
        1_000_000,
        100_000_000,
    )
    .await;
    asset_svc
        .record_asset_price(&stock, today - jiff::Span::new().days(400), 100.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, today, 110.0)
        .await
        .unwrap();

    // USD→EUR resolves 1:1 for today only — the window starts have no rate.
    let currency_svc = make_currency_service_with_rate_only_on(iso(today), 1_000_000);
    let uc = AccountDetailsUseCase::new(account_svc, asset_svc, currency_svc);
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    assert_eq!(holding.market_value, 110_000_000);
    assert_eq!(holding.period_performance.one_year, None);
}

// ACD-054 — the cash row never carries windowed returns.
#[tokio::test]
async fn period_performance_cash_row_is_all_none() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    account_svc
        .record_deposit(
            &account.id,
            entered(&iso(today - jiff::Span::new().days(500))),
            100_000_000,
            None,
        )
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let cash_row = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == system_cash_asset_id("EUR"))
        .expect("cash row present");
    assert_eq!(cash_row.period_performance.ytd, None);
    assert_eq!(cash_row.period_performance.one_year, None);
    assert_eq!(cash_row.period_performance.two_years, None);
    assert_eq!(cash_row.period_performance.five_years, None);
    assert_eq!(cash_row.period_performance.ten_years, None);
}

// ACD-055 — the YTD baseline is the prior 31 December, not 1 January: a price
// recorded on 1 January must not shift the start value.
#[tokio::test]
async fn period_performance_ytd_baseline_is_prior_december_31() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    let today = jiff::ZonedDateTime::now().date();
    let prior_year = today.year() - 1;
    let prior_october_first = jiff::civil::date(prior_year, 10, 1);
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        &iso(prior_october_first),
        1_000_000,
        100_000_000,
    )
    .await;
    // Baseline price on the prior 31 December; a 1 January observation is the
    // latest price and would be a wrong baseline pick.
    asset_svc
        .record_asset_price(&stock, jiff::civil::date(prior_year, 12, 31), 100.0)
        .await
        .unwrap();
    asset_svc
        .record_asset_price(&stock, jiff::civil::date(today.year(), 1, 1), 105.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc.get_account_details(&account.id, None).await.unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present");
    // start 100.00 (31 Dec) → end 105.00: 5.00%. A 1 January baseline reads 0%.
    assert_eq!(holding.period_performance.ytd, Some(5_000_000));
}

// ACD-054 — the as-of view never carries windowed returns.
#[tokio::test]
async fn period_performance_as_of_view_is_all_none() {
    let pool = make_pool().await;
    let (account_svc, asset_svc) = setup(&pool).await;
    let account = make_eur_account(&account_svc).await;
    let stock = make_stock(&asset_svc, "Windowed EUR Stock", "EUR").await;
    asset_svc.seed_cash_asset("EUR").await.unwrap();
    deposit_and_buy(
        &account_svc,
        &account.id,
        &stock,
        "2024-01-10",
        1_000_000,
        100_000_000,
    )
    .await;
    asset_svc
        .record_asset_price(&stock, day("2024-05-01"), 110.0)
        .await
        .unwrap();

    let uc =
        AccountDetailsUseCase::new(account_svc, asset_svc, make_currency_service_with_no_rate());
    let resp = uc
        .get_account_details(&account.id, Some(day("2024-06-01")))
        .await
        .unwrap();
    let holding = resp
        .holdings
        .iter()
        .find(|h| h.asset_id == stock)
        .expect("stock holding present in as-of view");
    assert_eq!(holding.period_performance.ytd, None);
    assert_eq!(holding.period_performance.one_year, None);
    assert_eq!(holding.period_performance.two_years, None);
    assert_eq!(holding.period_performance.five_years, None);
    assert_eq!(holding.period_performance.ten_years, None);
}
