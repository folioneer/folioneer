use super::*;
use crate::shared::domain::quantity::from_surface;
// This module contains both SQLite-backed integration tests (real in-memory DB,
// catch constraint violations) and mock-based unit tests (fast delegation checks).
// SQLite tests are grouped first; mock-based unit tests follow after the section header.
use crate::context::account::{
    AccountError, Holding, MockAccountRepository, MockFeeCatchUpRepository, MockHoldingRepository,
    MockTransactionRepository, SqliteAccountRepository, SqliteFeeScheduleRepository,
    SqliteHoldingNoteRepository, SqliteHoldingRepository, SqliteTransactionRepository,
};
use sqlx::sqlite::SqlitePoolOptions;

#[derive(Debug, thiserror::Error)]
#[error("simulated DB failure")]
struct SimulatedSaveError;

// to_holding_tx_error is the anyhow→typed bridge for the four
// holding-tx aggregate methods (buy/sell/correct/cancel) that still return
// `anyhow::Result`. One global test covers the three branches: known
// domain leaves route to their typed variant; everything else translates
// to Application(DatabaseError).
#[test]
fn to_holding_tx_error_maps_every_branch() {
    // AccountError leaf → Operation
    let op_err = AccountError::Oversell {
        available: 10,
        requested: 99,
    };
    assert!(matches!(
        to_holding_tx_error(anyhow::Error::new(op_err)),
        AccountError::Oversell {
            available: 10,
            requested: 99
        }
    ));

    // AccountError leaf → Validation
    assert!(matches!(
        to_holding_tx_error(anyhow::Error::new(AccountError::DateInFuture)),
        AccountError::DateInFuture
    ));

    // Anything else → Application(DatabaseError) (the catch-all path)
    assert!(matches!(
        to_holding_tx_error(anyhow::anyhow!("synthetic infra failure")),
        AccountError::DatabaseError
    ));
}

// to_open_holding_error is the anyhow→typed bridge for `Account::open_holding`
// (which still returns `anyhow::Result`). One global test covers the three
// branches: known domain leaves route to their typed variants; unrecognized
// errors translate to Application(DatabaseError).
#[test]
fn to_open_holding_error_maps_every_branch() {
    use crate::context::account::AccountError;
    use OpenHoldingError;

    // AccountError leaf → Validation
    assert!(matches!(
        to_open_holding_error(anyhow::Error::new(AccountError::InvalidTotalCost)),
        OpenHoldingError::Account(AccountError::InvalidTotalCost)
    ));

    // AccountError leaf → TxValidation
    assert!(matches!(
        to_open_holding_error(anyhow::Error::new(AccountError::QuantityNotPositive)),
        OpenHoldingError::Account(AccountError::QuantityNotPositive)
    ));

    // AccountError leaf → cash-line guard (CSH-061)
    assert!(matches!(
        to_open_holding_error(anyhow::Error::new(AccountError::OpeningBalanceOnCashAsset)),
        OpenHoldingError::Account(AccountError::OpeningBalanceOnCashAsset)
    ));

    // Anything else → Application(DatabaseError) (the catch-all path)
    assert!(matches!(
        to_open_holding_error(anyhow::anyhow!("synthetic infra failure")),
        OpenHoldingError::Account(AccountError::DatabaseError)
    ));
}

async fn setup(pool: &sqlx::Pool<sqlx::Sqlite>) -> (AccountService, String) {
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
    .with_fee_schedule_repo(Box::new(SqliteFeeScheduleRepository::new(pool.clone())))
    .with_holding_note_repo(Box::new(SqliteHoldingNoteRepository::new(pool.clone())));
    let asset_id = "test-asset-id".to_string();
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&asset_id)
    .bind("TestAsset")
    .bind("TST")
    .bind("Stocks")
    .bind("default-uncategorized")
    .bind("USD")
    .bind(1_i64)
    .execute(pool)
    .await
    .expect("seed asset row");
    (svc, asset_id)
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

async fn setup_service() -> AccountService {
    let pool = make_pool().await;
    AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
}

/// The portfolio's country as a test sets it: a country, or a read that fails.
struct CountryRead(Option<&'static str>);

#[async_trait]
impl PortfolioCountrySource for CountryRead {
    async fn portfolio_country(&self) -> anyhow::Result<String> {
        self.0
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("unreadable"))
    }
}

// CBM-014, ACC-041A — the implied method follows the portfolio's country, and a country
// that cannot be read is France's: the read never fails; the creation does.
#[tokio::test]
async fn cbm_014_the_implied_method_reads_france_when_the_country_cannot_be_read() {
    let german = setup_service()
        .await
        .with_portfolio_country(Arc::new(CountryRead(Some("DE"))));
    let implied = german.implied_cost_basis(None, None).await;
    assert_eq!(implied.method, CostBasisMethod::Fifo);
    assert_eq!(implied.country, "DE");

    let unreadable = setup_service()
        .await
        .with_portfolio_country(Arc::new(CountryRead(None)));
    let implied = unreadable.implied_cost_basis(None, None).await;
    assert_eq!(implied.method, CostBasisMethod::WeightedAverage);
    assert_eq!(implied.country, "FR");
    let refused = unreadable
        .create(
            "PEA".to_string(),
            "Bank".to_string(),
            "EUR".to_string(),
            false,
        )
        .await;
    assert!(matches!(refused, Err(AccountError::DatabaseError)));
}

// ACC-044 — an account is created and edited with its country and wrapper, read back as
// stored; an edit that does not name them (fees) keeps them.
#[tokio::test]
async fn acc_044_an_account_keeps_its_country_and_wrapper() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(
            "PEA".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            None,
            Some("fr_pea".to_string()),
        )
        .await
        .unwrap();
    let read = svc.get_by_id(&created.id).await.unwrap().unwrap();
    assert_eq!(
        (read.country.as_deref(), read.wrapper.as_deref()),
        (None, Some("fr_pea"))
    );

    let enabled = enable_management_fees(&svc, &read).await;
    assert_eq!(enabled.wrapper.as_deref(), Some("fr_pea"));

    let moved = svc
        .update_classified(
            created.id.clone(),
            "Depot".to_string(),
            String::new(),
            "EUR".to_string(),
            true,
            Some("DE".to_string()),
            Some("de_depot".to_string()),
        )
        .await
        .unwrap();
    let read = svc.get_by_id(&moved.id).await.unwrap().unwrap();
    assert_eq!(
        (read.country.as_deref(), read.wrapper.as_deref()),
        (Some("DE"), Some("de_depot"))
    );
}

// ACC-041/043 — a malformed country and a wrapper the lists do not know are refused with
// their own codes, and nothing is created; a known wrapper fits an account of any country.
#[tokio::test]
async fn acc_043_any_account_takes_a_known_wrapper_and_an_unknown_one_is_refused() {
    let svc = setup_service().await;
    let create = |name: &str, country: Option<&str>, wrapper: Option<&str>| {
        svc.create_classified(
            name.to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            country.map(str::to_string),
            wrapper.map(str::to_string),
        )
    };
    assert!(matches!(
        create("A", Some("fra"), None).await,
        Err(AccountError::InvalidCountry { .. })
    ));
    assert!(matches!(
        create("A", None, Some("isa")).await,
        Err(AccountError::WrapperNotAvailable { .. })
    ));
    assert!(svc.get_all().await.unwrap().is_empty());
    let french_in_spain = create("A", Some("ES"), Some("fr_pea")).await.unwrap();
    assert_eq!(french_in_spain.wrapper.as_deref(), Some("fr_pea"));
    let german_in_portfolio = create("B", None, Some("de_depot")).await.unwrap();
    assert_eq!(german_in_portfolio.wrapper.as_deref(), Some("de_depot"));
}

// ACC-043/044 — an edit keeps a stored wrapper the lists do not know (ACC-040), and a
// change of country never empties the wrapper.
#[tokio::test]
async fn acc_043_an_edit_keeps_a_wrapper_the_lists_do_not_know() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(
            "Plan".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            Some("ES".to_string()),
            None,
        )
        .await
        .unwrap();
    svc.account_repo
        .update(
            created
                .clone()
                .with_stored_classification(Some("ES".to_string()), Some("es_plan".to_string())),
        )
        .await
        .unwrap();

    let renamed = svc
        .update_classified(
            created.id.clone(),
            "Plan pensiones".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            Some("DE".to_string()),
            Some("es_plan".to_string()),
        )
        .await
        .unwrap();
    assert_eq!(
        (renamed.country.as_deref(), renamed.wrapper.as_deref()),
        (Some("DE"), Some("es_plan"))
    );

    assert!(matches!(
        svc.update_classified(
            created.id.clone(),
            "Plan pensiones".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            None,
            Some("it_pir".to_string()),
        )
        .await,
        Err(AccountError::WrapperNotAvailable { .. })
    ));
}

// ACC-002A (owner, 2026-11-22, #921) — an account's currency is fixed once created: an
// update giving another currency is refused, and the account keeps its own.
#[tokio::test]
async fn acc_002a_an_update_refuses_another_currency() {
    let svc = setup_service().await;
    let created = svc
        .create_classified(
            "Courant".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
            None,
            None,
        )
        .await
        .unwrap();

    let changed = svc
        .update_classified(
            created.id.clone(),
            "Courant".to_string(),
            String::new(),
            "USD".to_string(),
            false,
            None,
            None,
        )
        .await;

    assert!(matches!(changed, Err(AccountError::CurrencyNotChangeable)));
    let stored = svc.get_by_id(&created.id).await.unwrap().unwrap();
    assert_eq!(stored.currency, "EUR");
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

// FEE-077 — record_management_fee rejects when the account has the mechanism disabled
#[tokio::test]
async fn fee_077_record_management_fee_rejects_disabled_account() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Gated".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .record_management_fee(
            &account.id,
            asset_id,
            "2026-01-15".to_string(),
            1_000_000,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::ManagementFeesDisabled),
        "got: {err:?}"
    );
}

// FEE-077 — create_fee_schedule rejects when the account has the mechanism disabled
#[tokio::test]
async fn fee_077_create_fee_schedule_rejects_disabled_account() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Gated".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .create_fee_schedule(
            &account.id,
            asset_id,
            1_000_000,
            FeeFrequency::Monthly,
            "2026-01-01".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::ManagementFeesDisabled),
        "got: {err:?}"
    );
}

// FEE-074 — the scoped query returns only the given account's active
// schedules: another account's active schedule and the account's own
// inactive schedule are both excluded.
#[tokio::test]
async fn list_active_fee_schedules_for_account_excludes_other_accounts_and_inactive() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let second_asset_id = "test-asset-id-2".to_string();
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&second_asset_id)
    .bind("TestAsset2")
    .bind("TST2")
    .bind("Stocks")
    .bind("default-uncategorized")
    .bind("USD")
    .bind(1_i64)
    .execute(&pool)
    .await
    .expect("seed second asset row");

    let target = svc
        .create(
            "Target".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let target = enable_management_fees(&svc, &target).await;
    let other = svc
        .create("Other".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let other = enable_management_fees(&svc, &other).await;

    svc.create_fee_schedule(
        &target.id,
        asset_id.clone(),
        1_000_000,
        FeeFrequency::Monthly,
        "2026-01-01".to_string(),
        None,
    )
    .await
    .unwrap();
    svc.create_fee_schedule(
        &target.id,
        second_asset_id.clone(),
        2_000_000,
        FeeFrequency::Monthly,
        "2026-01-01".to_string(),
        None,
    )
    .await
    .unwrap();
    svc.update_fee_schedule(&target.id, &second_asset_id, 2_000_000, None, false)
        .await
        .unwrap();
    svc.create_fee_schedule(
        &other.id,
        asset_id.clone(),
        3_000_000,
        FeeFrequency::Monthly,
        "2026-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    let schedules = svc
        .list_active_fee_schedules_for_account(&target.id)
        .await
        .unwrap();
    assert_eq!(
        schedules.len(),
        1,
        "only the target account's active schedule must return, got: {schedules:?}"
    );
    assert_eq!(schedules[0].account_id, target.id);
    assert_eq!(schedules[0].asset_id, asset_id);
    assert!(schedules[0].active);
}

/// Seeds the system Cash Asset row + a large Deposit so existing buy/sell tests can
/// satisfy CSH-041 (purchase eligibility). Bypasses `AssetService` because these tests
/// only construct an `AccountService`.
async fn seed_cash_for_account(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    svc: &AccountService,
    account_id: &str,
    currency: &str,
) {
    let cash_asset_id = format!("system-cash-{}", currency.to_lowercase());
    sqlx::query(
        "INSERT OR IGNORE INTO categories (id, name, is_deleted) VALUES ('system-cash-category', 'cash', 0)",
    )
    .execute(pool)
    .await
    .expect("seed cash category");
    sqlx::query(
        "INSERT OR IGNORE INTO assets (id, name, reference, asset_class, category_id, currency, risk_level) \
         VALUES (?, ?, ?, 'Cash', 'system-cash-category', ?, 1)",
    )
    .bind(&cash_asset_id)
    .bind(format!("Cash {}", currency.to_uppercase()))
    .bind(currency.to_uppercase())
    .bind(currency)
    .execute(pool)
    .await
    .expect("seed cash asset");
    svc.record_deposit(
        account_id,
        "2020-01-01".to_string(),
        1_000_000_000_000,
        None,
    )
    .await
    .expect("seed cash deposit");
}

// R3 — duplicate name (case-insensitive) is rejected at creation
#[tokio::test]
async fn test_create_rejects_duplicate_name_case_insensitive() {
    let svc = setup_service().await;
    svc.create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .create("alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// #810 / ACC-003 — the case is ignored for every letter, an accented one included.
#[tokio::test]
async fn acc_003_names_differing_only_in_accented_capitals_are_one_name() {
    let svc = setup_service().await;
    svc.create(
        "Épargne".to_string(),
        String::new(),
        "EUR".to_string(),
        false,
    )
    .await
    .unwrap();
    let err = svc
        .create(
            "épargne".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
    let other = svc
        .create("Other".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .update(
            other.id,
            "éPARGNE".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// R3 — updating an account to a name used by another account is rejected
#[tokio::test]
async fn test_update_rejects_name_collision_with_other_account() {
    let svc = setup_service().await;
    svc.create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let beta = svc
        .create("Beta".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let err = svc
        .update(
            beta.id,
            "ALPHA".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NameAlreadyExists),
        "got: {err:?}"
    );
}

// R3 — updating an account with its own name (same case) must succeed
#[tokio::test]
async fn test_update_allows_same_name_on_same_account() {
    let svc = setup_service().await;
    let account = svc
        .create("Alpha".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let result = svc
        .update(
            account.id,
            "Alpha".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await;
    assert!(result.is_ok());
}

fn micro(v: i64) -> i64 {
    v * 1_000_000
}

// TRX-026 / TRX-030 — buy_holding persists transaction and updates holding VWAP
#[tokio::test]
async fn test_buy_holding_persists_transaction_and_holding() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    let tx = svc
        .buy_holding(
            &account.id,
            asset_id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(tx.account_id, account.id);
    assert_eq!(tx.asset_id, asset_id);
    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    let asset_holding = holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("asset holding present");
    assert_eq!(
        asset_holding.quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(asset_holding.average_price, micro(100));
}

// SEL-021 — sell_holding rejects oversell via AccountError
#[tokio::test]
async fn test_sell_holding_rejects_oversell() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(1)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    let err = svc
        .sell_holding(
            &account.id,
            asset_id,
            "2024-06-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::Oversell { .. }),
        "expected Oversell, got: {err:?}"
    );
}

// TRX-034 — cancel_transaction removes the holding when it was the last transaction
#[tokio::test]
async fn test_cancel_transaction_removes_holding_when_last() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    let tx = svc
        .buy_holding(
            &account.id,
            asset_id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    svc.cancel_transaction(&account.id, &tx.id).await.unwrap();
    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    assert!(
        holdings.iter().all(|h| h.asset_id != asset_id),
        "asset holding should be removed after cancel"
    );
    let txs = svc.get_transactions(&account.id, &asset_id).await.unwrap();
    assert!(
        txs.is_empty(),
        "transactions for the asset should be removed after cancel"
    );
}

// SEL-026 — full sell retains holding at quantity=0 with VWAP preserved
#[tokio::test]
async fn test_full_sell_retains_holding_at_zero_with_last_vwap() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(2)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    svc.sell_holding(
        &account.id,
        asset_id.clone(),
        "2024-06-01".to_string(),
        from_surface(micro(2)),
        micro(120),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    let h = holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding should exist after full sell");
    assert_eq!(h.quantity, 0, "holding should be retained at qty=0");
    assert_eq!(h.average_price, micro(100), "VWAP should be preserved");
}

// SEL-032 — correcting a purchase to a lower qty that would cause a cascading oversell is rejected
#[tokio::test]
async fn test_correct_purchase_rejected_when_causes_cascading_oversell() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    let buy = svc
        .buy_holding(
            &account.id,
            asset_id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(3)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    svc.sell_holding(
        &account.id,
        asset_id.clone(),
        "2024-06-01".to_string(),
        from_surface(micro(2)),
        micro(120),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    let err = svc
        .correct_transaction(
            &account.id,
            &buy.id,
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None, // total_amount (typed-total mode unused here)
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::CascadingOversell),
        "expected CascadingOversell, got: {err:?}"
    );
}

// TRX-027 — buy_holding propagates save failure so no partial state is committed
#[tokio::test]
async fn test_buy_holding_returns_error_when_save_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            let mut acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            // Seed enough cash so CSH-041 doesn't short-circuit before save() is called.
            acc.record_deposit("2020-01-01".to_string(), 1_000_000_000_000, None)
                .unwrap();
            acc.pending_changes.clear();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let result = svc
        .buy_holding(
            "any-account-id",
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await;

    let err = result.unwrap_err();
    // The repo save error is opaqued at the service boundary — translated
    // to AccountError::DatabaseError; the hint is preserved
    // server-side via tracing::error! at the same site.
    assert!(
        matches!(err, AccountError::DatabaseError),
        "buy_holding must surface save failures as Application(DatabaseError), got: {err:?}"
    );
}

// TDI-012 — an unparseable date is rejected before any repository call.
#[tokio::test]
async fn holding_snapshot_as_of_rejects_an_unparseable_date() {
    let svc = AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc
        .holding_snapshot_as_of("acc-1", "asset-1", "not-a-date")
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::InvalidDate));
}

/// An account repository that knows no account: the method read is the weighted
/// average (CBM-012).
fn unknown_account_repo() -> MockAccountRepository {
    let mut repo = MockAccountRepository::new();
    repo.expect_get_by_id().returning(|_| Ok(None));
    repo
}

// TDI-010 — a valid date over an empty history yields an empty snapshot.
#[tokio::test]
async fn holding_snapshot_as_of_returns_empty_for_an_account_with_no_transactions() {
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_get_by_account_asset()
        .once()
        .returning(|_, _| Ok(vec![]));
    let svc = AccountService::new(
        Box::new(unknown_account_repo()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let snap = svc
        .holding_snapshot_as_of("acc-1", "asset-1", "2024-07-01")
        .await
        .expect("a valid date with no transactions yields an empty snapshot");
    assert_eq!(snap.quantity, 0);
    assert_eq!(snap.average_price, 0);
}

// The cash line's snapshot is read over the whole account: the purchase of
// another asset, paid from the cash, counts.
#[tokio::test]
async fn holding_snapshot_as_of_reads_the_cash_line_over_the_whole_account() {
    let cash = crate::core::cash::system_cash_asset_id("EUR");
    let deposit = Transaction::new_deposit(
        "acc-1".to_string(),
        cash.clone(),
        "2024-06-01".to_string(),
        100_000_000,
        None,
    )
    .expect("deposit");
    let purchase = Transaction::new(
        "acc-1".to_string(),
        "asset-1".to_string(),
        crate::context::account::TransactionType::Purchase,
        "2024-06-05".to_string(),
        from_surface(4_000_000),
        10_000_000,
        1_000_000,
        0,
        40_000_000,
        None,
        None,
    )
    .expect("purchase");
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_get_all_for_account()
        .once()
        .returning(move |_| Ok(vec![deposit.clone(), purchase.clone()]));
    let svc = AccountService::new(
        Box::new(unknown_account_repo()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );

    let snap = svc
        .holding_snapshot_as_of("acc-1", &cash, "2024-07-01")
        .await
        .expect("snapshot");

    assert_eq!(snap.quantity, 60_000_000);
    assert_eq!(snap.average_price, 1_000_000);
}

// A repository failure on the transaction fetch surfaces as DatabaseError.
#[tokio::test]
async fn holding_snapshot_as_of_surfaces_repository_failure_as_database_error() {
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_get_by_account_asset()
        .once()
        .returning(|_, _| Err(anyhow::anyhow!("db down")));
    let svc = AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let err = svc
        .holding_snapshot_as_of("acc-1", "asset-1", "2024-07-01")
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError));
}

// -------------------------------------------------------------------------
// open_holding service tests (TRX-042 through TRX-056)
// -------------------------------------------------------------------------

// open_holding propagates save failure as Application(DatabaseError) — mirrors
// test_buy_holding_returns_error_when_save_fails for the typed-Result path
// (save_account_for_open_holding Err branch).
#[tokio::test]
async fn test_open_holding_returns_database_error_when_save_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            let acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let result = svc
        .open_holding(
            "any-account-id",
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
        )
        .await;

    let err = result.unwrap_err();
    use crate::use_cases::transaction::holding_transaction::OpenHoldingError;
    assert!(
        matches!(err, OpenHoldingError::Account(AccountError::DatabaseError)),
        "open_holding must surface save failures as Application(DatabaseError), got: {err:?}"
    );
}

// open_holding propagates repo load failure as Application(DatabaseError).
// Distinct from test_open_holding_returns_account_not_found (which exercises
// Ok(None) → Application(AccountNotFound)). This covers the Err branch of
// load_account_for_open_holding.
#[tokio::test]
async fn test_open_holding_returns_database_error_when_load_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let result = svc
        .open_holding(
            "any-account-id",
            "asset-1".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
        )
        .await;

    let err = result.unwrap_err();
    use crate::use_cases::transaction::holding_transaction::OpenHoldingError;
    assert!(
        matches!(err, OpenHoldingError::Account(AccountError::DatabaseError)),
        "open_holding must surface load failures as Application(DatabaseError), got: {err:?}"
    );
}

// TRX-056 — open_holding returns AccountNotFound when account does not exist
#[tokio::test]
async fn test_open_holding_returns_account_not_found() {
    let svc = setup_service().await;
    let err = svc
        .open_holding(
            "nonexistent-account-id",
            "some-asset-id".to_string(),
            "2024-01-01".to_string(),
            from_surface(micro(1)),
            micro(100),
        )
        .await
        .unwrap_err();
    use OpenHoldingError;
    assert!(
        matches!(
            err,
            OpenHoldingError::Account(AccountError::AccountNotFound { .. })
        ),
        "expected Application(AccountNotFound), got: {err:?}"
    );
}

// TRX-044 — open_holding propagates QuantityNotPositive through the service
#[tokio::test]
async fn test_open_holding_propagates_quantity_not_positive() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let err = svc
        .open_holding(
            &account.id,
            asset_id,
            "2024-01-01".to_string(),
            0, // quantity ≤ 0
            micro(100),
        )
        .await
        .unwrap_err();

    use crate::context::account::AccountError;
    use OpenHoldingError;
    assert!(
        matches!(
            err,
            OpenHoldingError::Account(AccountError::QuantityNotPositive)
        ),
        "expected TxValidation(QuantityNotPositive), got: {err:?}"
    );
}

// CSH-061 — open_holding rejects the account's cash line through the service
#[tokio::test]
async fn open_holding_rejects_cash_line_through_the_service() {
    use crate::context::account::AccountError;
    use OpenHoldingError;
    let pool = make_pool().await;
    let (svc, _asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let err = svc
        .open_holding(
            &account.id,
            crate::core::cash::system_cash_asset_id("EUR"),
            "2024-01-01".to_string(),
            micro(1),
            micro(100),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            OpenHoldingError::Account(AccountError::OpeningBalanceOnCashAsset)
        ),
        "expected Account(OpeningBalanceOnCashAsset), got: {err:?}"
    );
}

// TRX-045 — open_holding propagates InvalidTotalCost through the service
#[tokio::test]
async fn test_open_holding_propagates_invalid_total_cost() {
    use crate::context::account::AccountError;
    use OpenHoldingError;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let err = svc
        .open_holding(
            &account.id,
            asset_id,
            "2024-01-01".to_string(),
            micro(1),
            -1, // negative total_cost (zero is now valid, TRX-045)
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            OpenHoldingError::Account(AccountError::InvalidTotalCost)
        ),
        "expected Validation(InvalidTotalCost), got: {err:?}"
    );
}

// TRX-047 — open_holding persists transaction and holding with correct fields
#[tokio::test]
async fn test_open_holding_persists_transaction_and_holding() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    let tx = svc
        .open_holding(
            &account.id,
            asset_id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(200),
        )
        .await
        .unwrap();

    use crate::context::account::TransactionType;
    assert_eq!(tx.transaction_type, TransactionType::OpeningBalance);
    assert_eq!(tx.total_amount, micro(200), "total_amount = total_cost");
    assert_eq!(tx.fees, 0, "fees = 0");
    assert_eq!(tx.exchange_rate, 1_000_000, "exchange_rate = 1.0");
    // unit_price = floor(200_000_000 * 1_000_000 / 2_000_000) = 100_000_000
    assert_eq!(
        tx.unit_price,
        micro(100),
        "unit_price = total_cost / quantity"
    );

    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    assert_eq!(holdings.len(), 1);
    assert_eq!(
        holdings[0].quantity,
        crate::shared::domain::quantity::from_surface(micro(2))
    );
    assert_eq!(holdings[0].average_price, micro(100));
}

// TRX-048 — open_holding participates in VWAP alongside Purchase
#[tokio::test]
async fn test_open_holding_participates_in_vwap_alongside_purchase() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // OpeningBalance: 2 units, total_cost = 200
    svc.open_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(2)),
        micro(200),
    )
    .await
    .unwrap();

    // Purchase: 2 units @ 100 → total = 200
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-02-01".to_string(),
        from_surface(micro(2)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    let h = holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must exist after VWAP test operations");
    // VWAP = (200 + 200) / 4 = 100
    assert_eq!(
        h.quantity,
        crate::shared::domain::quantity::from_surface(micro(4))
    );
    assert_eq!(
        h.average_price,
        micro(100),
        "VWAP must include OpeningBalance totals"
    );
}

// TRX-049 — multiple open_holding entries for same pair are all persisted
#[tokio::test]
async fn test_open_holding_allows_multiple_for_same_pair() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();

    svc.open_holding(
        &account.id,
        asset_id.clone(),
        "2023-01-01".to_string(),
        from_surface(micro(1)),
        micro(100),
    )
    .await
    .unwrap();
    svc.open_holding(
        &account.id,
        asset_id.clone(),
        "2023-06-01".to_string(),
        from_surface(micro(2)),
        micro(200),
    )
    .await
    .unwrap();

    let txs = svc.get_transactions(&account.id, &asset_id).await.unwrap();
    assert_eq!(txs.len(), 2, "both opening balance rows must be persisted");

    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    assert_eq!(
        holdings[0].quantity,
        crate::shared::domain::quantity::from_surface(micro(3)),
        "quantities must accumulate"
    );
}

// TRX-031 — correct_transaction updates the persisted holding
#[tokio::test]
async fn test_correct_transaction_updates_holding() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    let tx = svc
        .buy_holding(
            &account.id,
            asset_id.clone(),
            "2024-01-01".to_string(),
            from_surface(micro(2)),
            micro(100),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap();
    svc.correct_transaction(
        &account.id,
        &tx.id,
        "2024-01-01".to_string(),
        from_surface(micro(2)),
        micro(200),
        micro(1),
        0,
        None, // total_amount (typed-total mode unused here)
        None,
    )
    .await
    .unwrap();
    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    let asset_holding = holdings
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("asset holding present");
    assert_eq!(
        asset_holding.average_price,
        micro(200),
        "VWAP should update to 200"
    );
}

// Note: pure delegate methods — read-side (get_all, get_by_id,
// get_holdings_for_account, get_holding_by_account_asset,
// get_transaction_by_id, get_transactions, get_asset_ids_for_account)
// and write-side (delete) — are exercised end-to-end against a real
// SQLite repository in tests/account_service_crud.rs
// (B33 — avoid trivial mock-passthrough tests).

// CSH-100 — record_deposit and record_withdrawal publish TransactionUpdated.
// Frontend reactivity (ACD-039, MKT-036) re-fetches on this signal.
//
// Pattern: do all setup first, THEN subscribe to the bus. New subscribers
// see the latest value but `changed()` only fires on subsequent updates,
// so this avoids racing against events emitted during setup.
#[tokio::test]
async fn csh_100_record_deposit_publishes_transaction_updated_event() {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
    .with_event_bus(Arc::clone(&bus));
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Subscribe AFTER setup — `changed()` fires only on the next publish.
    let mut rx = bus.subscribe();
    svc.record_deposit(&account.id, "2020-02-01".to_string(), 50_000_000, None)
        .await
        .unwrap();
    let event = rx
        .drain()
        .pop()
        .expect("TransactionUpdated event not received within 200ms");
    assert_eq!(event, Event::TransactionUpdated);
}

#[tokio::test]
async fn csh_100_record_withdrawal_publishes_transaction_updated_event() {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
    .with_event_bus(Arc::clone(&bus));
    let account = svc
        .create("Acc".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Subscribe AFTER setup so we only observe the withdrawal's event.
    let mut rx = bus.subscribe();
    svc.record_withdrawal(&account.id, "2020-02-01".to_string(), 100_000_000, None)
        .await
        .unwrap();
    let event = rx
        .drain()
        .pop()
        .expect("TransactionUpdated event not received within 200ms");
    assert_eq!(event, Event::TransactionUpdated);
}

// -------------------------------------------------------------------------
// Typed cash service error paths (B34) — mock-based unit tests for
// record_deposit / record_withdrawal covering all four typed-Result
// variants of AccountError. Happy paths are covered by the SQLite
// csh_100_* tests above.
// -------------------------------------------------------------------------

fn mock_cash_svc(ar: MockAccountRepository) -> AccountService {
    AccountService::new(
        Box::new(ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    )
}

// CSH-021 — non-positive deposit amount surfaces from `Transaction::new_deposit`
// (the cash factory's input validation, per Rule B').
#[tokio::test]
async fn record_deposit_returns_amount_not_positive_on_zero() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            Ok(Some(
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap(),
            ))
        });
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_deposit("acc", "2020-01-01".to_string(), 0, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::AmountNotPositive),
        "got: {err:?}"
    );
}

// load_account translates Ok(None) → AccountError::AccountNotFound.
#[tokio::test]
async fn record_deposit_returns_account_not_found_when_repo_returns_none() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| Ok(None));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_deposit("missing", "2020-01-01".to_string(), 100, None)
        .await
        .unwrap_err();
    match err {
        AccountError::AccountNotFound { account_id } => {
            assert_eq!(account_id, "missing");
        }
        other => panic!("expected AccountNotFound{{missing}}, got: {other:?}"),
    }
}

// load_account translates a repo Err → AccountError::DatabaseError.
#[tokio::test]
async fn record_deposit_returns_infrastructure_when_load_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_deposit("acc", "2020-01-01".to_string(), 100, None)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// save_account translates a repo Err → AccountError::DatabaseError.
#[tokio::test]
async fn record_deposit_returns_infrastructure_when_save_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            let acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_deposit("acc", "2020-01-01".to_string(), 100, None)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// CSH-031 — non-positive withdrawal amount surfaces from
// `Transaction::new_withdrawal` (the cash factory's input validation).
#[tokio::test]
async fn record_withdrawal_returns_amount_not_positive_on_zero() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            Ok(Some(
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap(),
            ))
        });
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_withdrawal("acc", "2020-01-01".to_string(), 0, None)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::AmountNotPositive),
        "got: {err:?}"
    );
}

// load_account translates Ok(None) → AccountError::AccountNotFound.
#[tokio::test]
async fn record_withdrawal_returns_account_not_found_when_repo_returns_none() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| Ok(None));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_withdrawal("missing", "2020-01-01".to_string(), 100, None)
        .await
        .unwrap_err();
    match err {
        AccountError::AccountNotFound { account_id } => {
            assert_eq!(account_id, "missing");
        }
        other => panic!("expected AccountNotFound{{missing}}, got: {other:?}"),
    }
}

// load_account translates a repo Err → AccountError::DatabaseError.
#[tokio::test]
async fn record_withdrawal_returns_infrastructure_when_load_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_withdrawal("acc", "2020-01-01".to_string(), 100, None)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// save_account translates a repo Err → AccountError::DatabaseError.
#[tokio::test]
async fn record_withdrawal_returns_infrastructure_when_save_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            // Seed both a Cash Holding AND a matching Deposit Transaction
            // via `Account::restore_with_positions`: `apply_cash_debit` runs
            // `replay_cash_holding()`, which rebuilds the running balance from
            // `transactions`, so a holding without its deposit would be refused.
            let acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            // CSH-080 only fails when current cash < requested amount. Seed
            // micro(1_000) (≈ €1,000) — comfortably above the test's micro(100)
            // withdrawal. Exact value isn't load-bearing; only the inequality.
            let cash_holding = Holding::restore(
                "h-cash".to_string(),
                acc.id.clone(),
                acc.cash_asset_id(),
                micro(1_000),
                1_000_000,
                0,
                None,
            );
            let seed_deposit = Transaction::new_deposit(
                acc.id.clone(),
                acc.cash_asset_id(),
                "2020-01-01".to_string(),
                micro(1_000),
                None,
            )
            .expect("seed deposit must validate");
            Ok(Some(Account::restore_with_positions(
                acc.id,
                acc.name,
                acc.bank_name,
                acc.currency,
                acc.management_fees_enabled,
                vec![cash_holding],
                vec![seed_deposit],
            )))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_withdrawal("acc", "2020-02-01".to_string(), micro(100), None)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// Account CRUD typed-error coverage (PR 5)
// -------------------------------------------------------------------------

// create surfaces find_by_name repo failure as Application(DatabaseError).
#[tokio::test]
async fn test_create_returns_database_error_when_find_by_name_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_find_by_name()
        .once()
        .returning(|_, _| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// create surfaces repo.create failure (after passing the uniqueness
// pre-check) as Application(DatabaseError).
#[tokio::test]
async fn test_create_returns_database_error_when_repo_create_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_find_by_name()
        .once()
        .returning(|_, _| Ok(None));
    mock_ar
        .expect_create()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc
        .create("Test".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

/// A unit of work over an empty in-memory database, for a service whose repositories are
/// mocks.
async fn memory_unit() -> UnitOfWork {
    use crate::shared::infrastructure::uow::{SqliteTransactionManager, TransactionManager};
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory pool opens");
    SqliteTransactionManager::new(pool)
        .begin()
        .await
        .expect("unit begins")
}

// delete surfaces repo failure as AccountError::DatabaseError.
#[tokio::test]
async fn test_delete_returns_database_error_when_repo_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_delete_in()
        .once()
        .returning(|_, _| Err(SimulatedSaveError.into()));
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_delete_all_of_account_in()
        .returning(|_, _| Ok(()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let err = svc
        .delete_in(&mut memory_unit().await, "any-id")
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// get_by_id translates raw repo failure to AccountError::DatabaseError.
#[tokio::test]
async fn get_by_id_translates_repo_failure_to_database_error() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_by_id()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc.get_by_id("any-id").await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// get_holdings_for_account translates raw repo failure to AccountError::DatabaseError.
#[tokio::test]
async fn get_holdings_for_account_translates_repo_failure_to_database_error() {
    let mut mock_hr = MockHoldingRepository::new();
    mock_hr
        .expect_get_by_account()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(mock_hr),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc.get_holdings_for_account("any-id").await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// FSD-022/026 — record_free_shares service method
// -------------------------------------------------------------------------

// FSD-022 — record_free_shares persists the transaction and updates the
// holding: quantity increases, cost basis unchanged (VWAP dilutes).
#[tokio::test]
async fn fsd_022_record_free_shares_persists_transaction_and_updates_holding() {
    // FSD-022 — end-to-end through AccountService (real SQLite)
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FSD Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Buy 10 units @ 100
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(10)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let holdings_before = svc.get_holdings_for_account(&account.id).await.unwrap();
    let cost_basis_before = holdings_before
        .iter()
        .find(|h| h.asset_id == asset_id)
        .map(|h| h.quantity as i128 * h.average_price as i128 / 100_000_000)
        .unwrap();

    // Record 5 free shares
    let tx = svc
        .record_free_shares(
            &account.id,
            asset_id.clone(),
            "2024-06-15".to_string(),
            from_surface(micro(5)),
            None,
        )
        .await
        .unwrap();

    // FSD-022 — returned Transaction must carry the FreeShares type and correct fields
    assert_eq!(
        tx.transaction_type,
        crate::context::account::TransactionType::FreeShares
    );
    assert_eq!(tx.asset_id, asset_id);
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(micro(5))
    );
    assert_eq!(tx.unit_price, 0, "unit_price must be 0 (FSD-023)");
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000"
    );
    assert_eq!(tx.fees, 0, "fees must be 0");
    assert_eq!(tx.total_amount, 0, "total_amount must be 0 (FSD-023)");
    assert!(tx.realized_pnl.is_none(), "realized_pnl must be None");

    let holdings_after = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap();

    // FSD-022a — quantity increased
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(15)),
        "quantity must be 15 after 10 + 5 free"
    );
    // FSD-023 — underlying cost unchanged → VWAP dilutes to the exact floored
    // value (TRX-026 floor convention).
    let expected_diluted_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_diluted_vwap,
        "average price must equal floor(cost_basis / new_quantity) after free-share distribution"
    );
}

// FSD-026 — record_free_shares publishes TransactionUpdated event on success.
#[tokio::test]
async fn fsd_026_record_free_shares_publishes_transaction_updated_event() {
    // FSD-026 — TransactionUpdated must be emitted after a successful distribution
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
    .with_event_bus(Arc::clone(&bus));

    let (_, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FSD Acc".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(10)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    // Subscribe AFTER setup so only the free-shares event is observed.
    let mut rx = bus.subscribe();
    svc.record_free_shares(
        &account.id,
        asset_id.clone(),
        "2024-06-15".to_string(),
        from_surface(micro(5)),
        None,
    )
    .await
    .unwrap();

    let event = rx
        .drain()
        .pop()
        .expect("TransactionUpdated event not received within 200ms");
    use crate::core::event_bus::Event;
    assert_eq!(
        event,
        Event::TransactionUpdated,
        "record_free_shares must publish TransactionUpdated (FSD-026)"
    );
}

// INT-025/050 — record_interest publishes TransactionUpdated on success; the
// account has management_fees_enabled = false, proving the interest path is
// independent of the fee parameter (INT-050).
#[tokio::test]
async fn int_025_record_interest_publishes_transaction_updated_event() {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    )
    .with_event_bus(Arc::clone(&bus));

    let (_, asset_id) = setup(&pool).await;
    // INT-050 — fees stay disabled; interest must work regardless.
    let account = svc
        .create(
            "INT Acc".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(10)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    // Subscribe AFTER setup so only the interest event is observed.
    let mut rx = bus.subscribe();
    svc.record_interest(
        &account.id,
        asset_id.clone(),
        "2024-06-15".to_string(),
        None,
        Some(from_surface(micro(1))),
        None,
    )
    .await
    .unwrap();

    let event = rx
        .drain()
        .pop()
        .expect("TransactionUpdated event not received within 200ms");
    use crate::core::event_bus::Event;
    assert_eq!(
        event,
        Event::TransactionUpdated,
        "record_interest must publish TransactionUpdated (INT-025)"
    );
}

// FSD-022 — record_free_shares propagates save failure as Application(DatabaseError).
#[tokio::test]
async fn fsd_022_record_free_shares_returns_database_error_when_save_fails() {
    // FSD-022 — Unit-of-Work failure surface
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            // Seed a holding so the apply_free_shares call reaches save()
            let mut acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            // Seed cash first (CSH-041 — a buy needs sufficient cash), then a buy
            // so the holding exists.
            acc.record_deposit("2024-01-01".to_string(), micro(1_000), None)
                .expect("seed deposit");
            acc.buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(5)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .expect("seed buy");
            acc.pending_changes.clear();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let err = svc
        .record_free_shares(
            "any-id",
            "asset-1".to_string(),
            "2024-06-15".to_string(),
            from_surface(micro(3)),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::DatabaseError),
        "record_free_shares must surface save failures as Application(DatabaseError), got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// FEE-012/021/022/023/027 — record_management_fee service method
// -------------------------------------------------------------------------

// FEE-012 — record_management_fee persists the transaction and updates the holding:
// quantity decreases, cost basis unchanged (VWAP concentrates).
#[tokio::test]
async fn fee_012_record_management_fee_persists_transaction_and_updates_holding() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Buy 100 units @ 50 (total cost = 5000 in account currency).
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    // Record a 1% management fee (1_000_000 micro-percent).
    // Expected removed qty = floor(100_000_000 × 1_000_000 / 100_000_000) = 1_000_000 (1 unit).
    let tx = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            "2024-06-30".to_string(),
            1_000_000,
            None,
        )
        .await
        .unwrap();

    // FEE-012 — returned Transaction must carry ManagementFee type and zero-cost packing.
    assert_eq!(
        tx.transaction_type,
        crate::context::account::TransactionType::ManagementFee
    );
    assert_eq!(tx.asset_id, asset_id);
    assert_eq!(tx.unit_price, 0, "unit_price must be 0 (FEE-023)");
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000"
    );
    assert_eq!(tx.fees, 0, "fees must be 0");
    assert_eq!(tx.total_amount, 0, "total_amount must be 0 (FEE-023)");
    assert!(tx.realized_pnl.is_none(), "realized_pnl must be None");

    let holdings_after = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding for asset_id must exist after management fee deduction");

    // FEE-023 — VWAP concentrates: qty decreases, cost basis unchanged.
    assert!(
        holding_after.quantity < from_surface(micro(100)),
        "quantity must decrease after fee deduction"
    );
}

// FEE-050 — a fee deduction reduces quantity but leaves the recorded cost
// basis UNCHANGED, so the average cost per share rises (VWAP concentrates).
#[tokio::test]
async fn fee_050_management_fee_preserves_cost_basis_and_raises_average_price() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE-050".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Buy 100 units @ 50 → cost basis = 100 × 50 = 5000 (account currency).
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let holdings_before = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_before = holdings_before
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must exist after buy")
        .clone();
    let cost_basis_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

    // Record a 1% management fee — removes floor(100 × 1%) = 1 unit.
    svc.record_management_fee(
        &account.id,
        asset_id.clone(),
        "2024-06-30".to_string(),
        1_000_000,
        None,
    )
    .await
    .unwrap();

    let holdings_after = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must still exist after fee deduction")
        .clone();
    let cost_basis_after =
        holding_after.quantity as i128 * holding_after.average_price as i128 / 100_000_000;

    // FEE-050 — quantity dropped …
    assert!(
        holding_after.quantity < holding_before.quantity,
        "quantity must decrease after a fee deduction (FEE-050)"
    );
    // … the recorded cost basis is left UNCHANGED — the average price absorbs the
    // change by concentrating to floor(cost_basis / new_quantity) (FEE-023, TRX-026
    // floor convention). The stored VWAP must equal that exact floored value.
    let expected_concentrated_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_concentrated_vwap,
        "average price must equal floor(cost_basis / new_quantity) — cost basis unchanged (FEE-050/023)"
    );
    // … so the average cost per share rises (VWAP concentrates).
    assert!(
        holding_after.average_price > holding_before.average_price,
        "average price must rise as the cost basis concentrates over fewer shares (FEE-050)"
    );
    // The cost basis is preserved up to the per-share floor error (< 1 micro-unit
    // per remaining share); it can only round DOWN, never up.
    let shares_after =
        holding_after.quantity / crate::shared::domain::quantity::QUANTITY_UNIT as i64;
    assert!(
        cost_basis_after <= cost_basis_before
            && cost_basis_after > cost_basis_before - (shares_after as i128 + 1),
        "cost basis must be unchanged within the floor tolerance (FEE-050): before={cost_basis_before}, after={cost_basis_after}"
    );
}

// FEE-021 — PercentageNotPositive when percent_micros <= 0.
#[tokio::test]
async fn fee_021_record_management_fee_rejects_zero_percent() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE Zero".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            "2024-06-30".to_string(),
            0,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::PercentageNotPositive),
        "expected PercentageNotPositive, got: {err:?}"
    );
}

// FEE-021 — PercentageAboveHundred when percent_micros > 100_000_000.
#[tokio::test]
async fn fee_021_record_management_fee_rejects_above_hundred_percent() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE Above100".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            "2024-06-30".to_string(),
            100_000_001,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::PercentageAboveHundred),
        "expected PercentageAboveHundred, got: {err:?}"
    );
}

// FEE-022 — AccountNotFound when the account does not exist.
#[tokio::test]
async fn fee_022_record_management_fee_rejects_unknown_account() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;

    let err = svc
        .record_management_fee(
            "nonexistent-account",
            asset_id.clone(),
            "2024-06-30".to_string(),
            1_000_000,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::AccountNotFound { .. }),
        "expected AccountNotFound, got: {err:?}"
    );
}

// FEE-027 — record_management_fee propagates save failure as DatabaseError.
#[tokio::test]
async fn fee_027_record_management_fee_returns_database_error_when_save_fails() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar
        .expect_get_with_holdings_and_transactions()
        .once()
        .returning(|_| {
            let mut acc =
                Account::new("Test".to_string(), String::new(), "EUR".to_string(), false).unwrap();
            acc.management_fees_enabled = true;
            acc.record_deposit("2024-01-01".to_string(), micro(1_000), None)
                .expect("seed deposit");
            acc.buy_holding(
                "asset-1".to_string(),
                "2024-01-01".to_string(),
                from_surface(micro(10)),
                micro(100),
                micro(1),
                0,
                None,
                None,
            )
            .expect("seed buy");
            acc.pending_changes.clear();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let err = svc
        .record_management_fee(
            "any-id",
            "asset-1".to_string(),
            "2024-06-30".to_string(),
            1_000_000,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::DatabaseError),
        "record_management_fee must surface save failures as DatabaseError, got: {err:?}"
    );
}

// FEE-027 — a one-off fee dated before a later Sell is rejected when the
// removal would starve that Sell in chronological replay (CascadingOversell).
#[tokio::test]
async fn fee_027_record_management_fee_rejects_one_off_downstream_oversell() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE-027".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Buy 100 on 2024-01-01, then sell all 100 on 2024-03-01 (closes the position).
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    svc.sell_holding(
        &account.id,
        asset_id.clone(),
        "2024-03-01".to_string(),
        from_surface(micro(100)),
        micro(60),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    // A 10% fee on 2024-02-01 would remove 10 units, leaving 90 — the later
    // 2024-03-01 sell of 100 can then no longer source its quantity.
    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            "2024-02-01".to_string(),
            10_000_000,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::CascadingOversell),
        "a one-off fee that starves a later sell must be rejected with CascadingOversell, got: {err:?}"
    );
}

/// An account with management fees enabled, cash, and `quantity` of the asset bought
/// on 2024-01-01.
async fn account_holding(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    svc: &AccountService,
    asset_id: &str,
    name: &str,
    quantity: i64,
) -> Account {
    let account = svc
        .create(name.to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    let account = enable_management_fees(svc, &account).await;
    seed_cash_for_account(pool, svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.to_string(),
        "2024-01-01".to_string(),
        from_surface(quantity),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    account
}

// SPL-012 — a one-off fee that removes the whole position before a later split leaves
// that split nothing to rescale: the fee is refused with the split's own code.
#[tokio::test]
async fn spl_012_a_fee_that_empties_the_position_before_a_split_is_refused() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = account_holding(&pool, &svc, &asset_id, "SPL-012-fee", micro(100)).await;
    svc.record_split(
        &account.id,
        asset_id.clone(),
        "2024-03-01".to_string(),
        2_000_000,
        None,
    )
    .await
    .unwrap();

    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            "2024-02-01".to_string(),
            100_000_000,
            None,
        )
        .await
        .unwrap_err();

    assert!(matches!(err, AccountError::ClosedPosition), "{err:?}");
}

// SPL-021 — a one-off fee, or a back-dated sale, that leaves a later reverse split a
// position it floors to nothing is refused with the split's own code.
#[tokio::test]
async fn spl_021_a_fee_or_a_sale_before_a_split_that_then_collapses_is_refused() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = account_holding(&pool, &svc, &asset_id, "SPL-021-fee", 3).await;
    svc.record_split(
        &account.id,
        asset_id.clone(),
        "2024-03-01".to_string(),
        4_000,
        None,
    )
    .await
    .unwrap();

    let fee = svc
        .record_management_fee_by_resulting_quantity(
            &account.id,
            asset_id.clone(),
            "2024-02-01".to_string(),
            from_surface(1),
            None,
        )
        .await
        .unwrap_err();
    let sale = svc
        .sell_holding(
            &account.id,
            asset_id.clone(),
            "2024-02-01".to_string(),
            from_surface(1),
            micro(60),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(fee, AccountError::SplitCollapsesPosition),
        "{fee:?}"
    );
    assert!(
        matches!(sale, AccountError::SplitCollapsesPosition),
        "{sale:?}"
    );
}

// DIV-022 — a dividend whose amount, converted, floors to nothing is refused.
#[tokio::test]
async fn div_022_a_dividend_that_converts_to_nothing_is_refused() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = account_holding(&pool, &svc, &asset_id, "DIV-022", micro(100)).await;

    let err = svc
        .record_dividend(
            &account.id,
            asset_id.clone(),
            "2024-02-01".to_string(),
            1,
            500_000,
            None,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, AccountError::TotalAmountNotPositive),
        "{err:?}"
    );
}

// -------------------------------------------------------------------------
// INT-021/022/023/024 — record_interest service method
// -------------------------------------------------------------------------

// INT-022 — percent mode: credited qty = floor(holding_qty_as_of(date) × percent / 100%);
// the holding gains the credit at zero cost (VWAP dilutes, INT-024).
#[tokio::test]
async fn int_022_record_interest_percent_mode_credits_and_dilutes() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "INT Account".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Buy 100 units @ 50.
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let holdings_before = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_before = holdings_before
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap()
        .clone();
    let cost_basis_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

    // Record a 10% interest (10_000_000 micro-percent).
    // Expected credited qty = floor(100_000_000 × 10_000_000 / 100_000_000) = 10 units.
    let tx = svc
        .record_interest(
            &account.id,
            asset_id.clone(),
            "2024-12-31".to_string(),
            Some(10_000_000),
            None,
            None,
        )
        .await
        .unwrap();

    // INT-024 — returned Transaction must carry the Interest type and zero-cost packing.
    assert_eq!(
        tx.transaction_type,
        crate::context::account::TransactionType::Interest
    );
    assert_eq!(tx.asset_id, asset_id);
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(micro(10)),
        "credited qty must be 10% of 100"
    );
    assert_eq!(tx.unit_price, 0, "unit_price must be 0 (INT-024)");
    assert_eq!(
        tx.exchange_rate, 1_000_000,
        "exchange_rate must be 1_000_000"
    );
    assert_eq!(tx.fees, 0, "fees must be 0");
    assert_eq!(tx.total_amount, 0, "total_amount must be 0 (INT-024)");
    assert!(tx.realized_pnl.is_none(), "realized_pnl must be None");

    let holdings_after = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap();
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(110)),
        "quantity must be 110 after 100 + 10 interest"
    );
    // INT-024 — cost basis unchanged → VWAP dilutes to floor(cost_basis / new_quantity).
    let expected_diluted_vwap =
        (cost_basis_before * 100_000_000 / holding_after.quantity as i128) as i64;
    assert_eq!(
        holding_after.average_price, expected_diluted_vwap,
        "average price must equal floor(cost_basis / new_quantity) after the interest credit"
    );
}

// INT-021 — quantity mode: the provided quantity is credited directly.
#[tokio::test]
async fn int_021_record_interest_quantity_mode_credits_units() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "INT Qty".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let tx = svc
        .record_interest(
            &account.id,
            asset_id.clone(),
            "2024-12-31".to_string(),
            None,
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        tx.quantity,
        crate::shared::domain::quantity::from_surface(micro(5))
    );

    let holdings_after = svc.get_holdings_for_account(&account.id).await.unwrap();
    let holding_after = holdings_after
        .iter()
        .find(|h| h.asset_id == asset_id)
        .unwrap();
    assert_eq!(
        holding_after.quantity,
        crate::shared::domain::quantity::from_surface(micro(105)),
        "quantity must be 105 after 100 + 5 interest"
    );
}

// INT-021 — both or neither of percent / quantity → InterestAmountInvalid.
#[tokio::test]
async fn int_021_record_interest_rejects_both_and_neither() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "INT XOR".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = svc
        .record_interest(
            &account.id,
            asset_id.clone(),
            "2024-12-31".to_string(),
            Some(1_000_000),
            Some(from_surface(micro(5))),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::InterestAmountInvalid),
        "both provided must be rejected, got: {err:?}"
    );

    let err = svc
        .record_interest(
            &account.id,
            asset_id.clone(),
            "2024-12-31".to_string(),
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::InterestAmountInvalid),
        "neither provided must be rejected, got: {err:?}"
    );
}

// INT-023 — quantity-mode interest on the Cash Asset credits the cash balance:
// deposit 1000, interest 50 → 1050.
#[tokio::test]
async fn int_023_record_interest_credits_cash_line() {
    let pool = make_pool().await;
    let (svc, _asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "INT Cash".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    // Seed the system Cash Asset row (FK target), then deposit 1000.
    sqlx::query(
        "INSERT OR IGNORE INTO categories (id, name, is_deleted) VALUES ('system-cash-category', 'cash', 0)",
    )
    .execute(&pool)
    .await
    .expect("seed cash category");
    sqlx::query(
        "INSERT OR IGNORE INTO assets (id, name, reference, asset_class, category_id, currency, risk_level) \
         VALUES ('system-cash-eur', 'Cash EUR', 'EUR', 'Cash', 'system-cash-category', 'EUR', 1)",
    )
    .execute(&pool)
    .await
    .expect("seed cash asset");
    svc.record_deposit(&account.id, "2024-01-01".to_string(), micro(1_000), None)
        .await
        .unwrap();

    svc.record_interest(
        &account.id,
        "system-cash-eur".to_string(),
        "2024-06-15".to_string(),
        None,
        Some(micro(50)),
        None,
    )
    .await
    .unwrap();

    let holdings = svc.get_holdings_for_account(&account.id).await.unwrap();
    let cash = holdings
        .iter()
        .find(|h| h.asset_id == "system-cash-eur")
        .expect("cash holding must exist");
    assert_eq!(
        cash.quantity,
        micro(1_050),
        "cash balance must be 1000 + 50 after the interest credit (INT-023)"
    );
}

// -------------------------------------------------------------------------
// FEE-030/031/032/033/034 — create_fee_schedule service method
// -------------------------------------------------------------------------

// FEE-030 — create_fee_schedule persists the schedule and returns it.
#[tokio::test]
async fn fee_030_create_fee_schedule_returns_schedule() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Schedule Acct".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let schedule = svc
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000, // 1%
            FeeFrequency::Monthly,
            "2024-01-01".to_string(),
            None,
        )
        .await
        .unwrap();

    assert_eq!(schedule.account_id, account.id);
    assert_eq!(schedule.asset_id, asset_id);
    assert_eq!(schedule.annual_rate_percent_micros, 1_000_000);
    assert!(matches!(schedule.frequency, FeeFrequency::Monthly));
    assert!(schedule.active);
    assert!(schedule.last_applied_period.is_none());
}

// FEE-033 — creating a schedule persists it but removes NO shares; the holding
// quantity is unchanged after create_fee_schedule (deductions come only from
// generation, FEE-04x).
#[tokio::test]
async fn fee_033_create_fee_schedule_removes_no_shares() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "FEE-033".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;
    seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;

    // Establish a holding of 100 units.
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        "2024-01-01".to_string(),
        from_surface(micro(100)),
        micro(50),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();

    let quantity_before = svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap()
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must exist after buy")
        .quantity;

    // Create a schedule with a start_date well in the past — if creation itself
    // removed shares (or eagerly generated), the quantity would drop here.
    svc.create_fee_schedule(
        &account.id,
        asset_id.clone(),
        1_000_000, // 1%
        FeeFrequency::Monthly,
        "2024-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    let quantity_after = svc
        .get_holdings_for_account(&account.id)
        .await
        .unwrap()
        .iter()
        .find(|h| h.asset_id == asset_id)
        .expect("holding must still exist after create_fee_schedule")
        .quantity;

    // FEE-033 — schedule creation removes no shares.
    assert_eq!(
        quantity_after, quantity_before,
        "create_fee_schedule must not remove any shares (FEE-033)"
    );
}

// FEE-031 — ScheduleAlreadyExists when a schedule exists for the (account, asset) pair.
#[tokio::test]
async fn fee_031_create_fee_schedule_rejects_duplicate() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Dup Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    svc.create_fee_schedule(
        &account.id,
        asset_id.clone(),
        1_000_000,
        FeeFrequency::Monthly,
        "2024-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    let err = svc
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            2_000_000,
            FeeFrequency::Quarterly,
            "2024-01-01".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::ScheduleAlreadyExists),
        "expected ScheduleAlreadyExists, got: {err:?}"
    );
}

// FEE-032 — RateNotPositive when annual_rate_percent_micros <= 0.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_zero_rate() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Rate Zero".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = svc
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            0,
            FeeFrequency::Monthly,
            "2024-01-01".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::RateNotPositive),
        "expected RateNotPositive, got: {err:?}"
    );
}

// FEE-032 — RateAboveHundred when rate > 100_000_000.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_rate_above_hundred() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Rate High".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = svc
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            100_000_001,
            FeeFrequency::Monthly,
            "2024-01-01".to_string(),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::RateAboveHundred),
        "expected RateAboveHundred, got: {err:?}"
    );
}

// FEE-032 — EndBeforeStart when end_date <= start_date.
#[tokio::test]
async fn fee_032_create_fee_schedule_rejects_end_before_start() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "End Before".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    let err = svc
        .create_fee_schedule(
            &account.id,
            asset_id.clone(),
            1_000_000,
            FeeFrequency::Monthly,
            "2024-12-01".to_string(),
            Some("2024-01-01".to_string()),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::EndBeforeStart),
        "expected EndBeforeStart, got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// FEE-060/061 — update_fee_schedule service method
// -------------------------------------------------------------------------

// FEE-060 — update_fee_schedule returns the updated schedule.
#[tokio::test]
async fn fee_060_update_fee_schedule_returns_updated_schedule() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Update Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    svc.create_fee_schedule(
        &account.id,
        asset_id.clone(),
        1_000_000,
        FeeFrequency::Monthly,
        "2024-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    let updated = svc
        .update_fee_schedule(
            &account.id,
            &asset_id,
            2_000_000,
            Some("2025-12-31".to_string()),
            true,
        )
        .await
        .unwrap();

    assert_eq!(updated.annual_rate_percent_micros, 2_000_000);
    assert_eq!(updated.end_date, Some("2025-12-31".to_string()));
    assert!(updated.active);
    // FEE-061 — frequency and start_date are NOT changed by update.
    assert!(matches!(updated.frequency, FeeFrequency::Monthly));
    assert_eq!(updated.start_date, "2024-01-01");
}

// FEE-060 — ScheduleNotFound when no schedule exists for the pair.
#[tokio::test]
async fn fee_060_update_fee_schedule_rejects_missing_schedule() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "NoSched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = svc
        .update_fee_schedule(&account.id, &asset_id, 1_000_000, None, true)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::ScheduleNotFound),
        "expected ScheduleNotFound, got: {err:?}"
    );
}

// -------------------------------------------------------------------------
// FEE-062 — delete_fee_schedule service method
// -------------------------------------------------------------------------

// FEE-062 — delete_fee_schedule succeeds and the schedule is gone.
#[tokio::test]
async fn fee_062_delete_fee_schedule_removes_schedule() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Del Sched".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    svc.create_fee_schedule(
        &account.id,
        asset_id.clone(),
        1_000_000,
        FeeFrequency::Monthly,
        "2024-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    svc.delete_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();

    let found = svc.get_fee_schedule(&account.id, &asset_id).await.unwrap();
    assert!(found.is_none(), "schedule must be absent after delete");
}

// FEE-062 — delete_fee_schedule is a no-op when no schedule exists (silent).
#[tokio::test]
async fn fee_062_delete_fee_schedule_is_silent_on_missing() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Del None".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    // Should not error when no schedule exists.
    svc.delete_fee_schedule(&account.id, &asset_id)
        .await
        .unwrap();
}

// -------------------------------------------------------------------------
// FEE-030 (read) — get_fee_schedule service method
// -------------------------------------------------------------------------

// FEE-030 — get_fee_schedule returns None when no schedule exists.
#[tokio::test]
async fn fee_030_get_fee_schedule_returns_none_when_absent() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Get None".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let found = svc.get_fee_schedule(&account.id, &asset_id).await.unwrap();
    assert!(found.is_none());
}

// FEE-030 — get_fee_schedule returns the schedule when it exists.
#[tokio::test]
async fn fee_030_get_fee_schedule_returns_schedule_when_present() {
    use crate::context::account::FeeFrequency;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Get Present".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();
    let account = enable_management_fees(&svc, &account).await;

    svc.create_fee_schedule(
        &account.id,
        asset_id.clone(),
        1_500_000,
        FeeFrequency::Quarterly,
        "2024-01-01".to_string(),
        None,
    )
    .await
    .unwrap();

    let found = svc.get_fee_schedule(&account.id, &asset_id).await.unwrap();
    assert!(found.is_some());
    let schedule = found.unwrap();
    assert_eq!(schedule.annual_rate_percent_micros, 1_500_000);
    assert!(matches!(schedule.frequency, FeeFrequency::Quarterly));
}

// -------------------------------------------------------------------------
// HNO-010/011/020/021/040 — holding note CRUD
// -------------------------------------------------------------------------

/// Creates an account, funds it, and buys the setup asset so the
/// (account, asset) pair has transaction history (HNO-011 eligibility).
async fn make_account_with_held_asset(
    pool: &sqlx::Pool<sqlx::Sqlite>,
    svc: &AccountService,
    asset_id: &str,
) -> Account {
    let account = svc
        .create("Noted".to_string(), String::new(), "EUR".to_string(), false)
        .await
        .unwrap();
    seed_cash_for_account(pool, svc, &account.id, "EUR").await;
    svc.buy_holding(
        &account.id,
        asset_id.to_string(),
        "2024-01-15".to_string(),
        from_surface(1_000_000),
        100_000_000,
        1_000_000,
        0,
        None,
        None,
    )
    .await
    .unwrap();
    account
}

// HNO-020/021/040 — upsert → get → full replace → delete → delete-again no-op
#[tokio::test]
async fn hno_020_holding_note_round_trip() {
    use crate::context::account::ThresholdDirection;
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = make_account_with_held_asset(&pool, &svc, &asset_id).await;

    // Upsert stores the trimmed text (HNO-011).
    let note = svc
        .upsert_holding_note(
            &account.id,
            asset_id.clone(),
            "  buy 7 below 150  ".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(note.text, "buy 7 below 150");

    let notes = svc.get_holding_notes(&account.id).await.unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].asset_id, asset_id);
    assert_eq!(notes[0].text, "buy 7 below 150");
    assert!(notes[0].threshold_price.is_none());
    assert!(notes[0].threshold_direction.is_none());

    // HNO-020 — upsert fully replaces the note for the pair.
    svc.upsert_holding_note(
        &account.id,
        asset_id.clone(),
        "sell above 200".to_string(),
        Some(200_000_000),
        Some(ThresholdDirection::Above),
    )
    .await
    .unwrap();
    let notes = svc.get_holding_notes(&account.id).await.unwrap();
    assert_eq!(notes.len(), 1, "upsert must replace, not add");
    assert_eq!(notes[0].text, "sell above 200");
    assert_eq!(notes[0].threshold_price, Some(200_000_000));
    assert_eq!(
        notes[0].threshold_direction,
        Some(ThresholdDirection::Above)
    );

    // HNO-021 — delete removes the note; a second delete is a no-op success.
    svc.delete_holding_note(&account.id, &asset_id)
        .await
        .unwrap();
    assert!(svc.get_holding_notes(&account.id).await.unwrap().is_empty());
    svc.delete_holding_note(&account.id, &asset_id)
        .await
        .expect("deleting a non-existent note must be a no-op success");
}

// HNO-020 — writing a note announces it, so an open view refreshes on the note's own
// signal rather than on a broader one.
#[tokio::test]
async fn hno_020_upsert_holding_note_publishes_holding_note_updated() {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let (svc, asset_id) = setup(&pool).await;
    let svc = svc.with_event_bus(Arc::clone(&bus));
    let account = make_account_with_held_asset(&pool, &svc, &asset_id).await;

    // Subscribe AFTER setup — `changed()` fires only on the next publish.
    let mut rx = bus.subscribe();
    svc.upsert_holding_note(&account.id, asset_id, "watch".to_string(), None, None)
        .await
        .unwrap();
    let event = rx
        .drain()
        .pop()
        .expect("HoldingNoteUpdated not received within 200ms");
    assert_eq!(event, Event::HoldingNoteUpdated);
}

// HNO-021 — deleting a note announces it the same way.
#[tokio::test]
async fn hno_021_delete_holding_note_publishes_holding_note_updated() {
    let pool = make_pool().await;
    let bus = Arc::new(SideEffectEventBus::new());
    let (svc, asset_id) = setup(&pool).await;
    let svc = svc.with_event_bus(Arc::clone(&bus));
    let account = make_account_with_held_asset(&pool, &svc, &asset_id).await;
    svc.upsert_holding_note(
        &account.id,
        asset_id.clone(),
        "watch".to_string(),
        None,
        None,
    )
    .await
    .unwrap();

    let mut rx = bus.subscribe();
    svc.delete_holding_note(&account.id, &asset_id)
        .await
        .unwrap();
    let event = rx
        .drain()
        .pop()
        .expect("HoldingNoteUpdated not received within 200ms");
    assert_eq!(event, Event::HoldingNoteUpdated);
}

// HNO-011 — the cash line cannot carry a note
#[tokio::test]
async fn hno_011_upsert_holding_note_rejects_cash_line() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = make_account_with_held_asset(&pool, &svc, &asset_id).await;

    let err = svc
        .upsert_holding_note(
            &account.id,
            "system-cash-eur".to_string(),
            "note on cash".to_string(),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::NoteOnCashAsset), "got: {err:?}");
}

// HNO-011 — a pair without any transaction entry cannot carry a note
#[tokio::test]
async fn hno_011_upsert_holding_note_rejects_unheld_pair() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    let account = svc
        .create(
            "Unheld".to_string(),
            String::new(),
            "EUR".to_string(),
            false,
        )
        .await
        .unwrap();

    let err = svc
        .upsert_holding_note(
            &account.id,
            asset_id.clone(),
            "never traded".to_string(),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::NoteOnUnheldAsset),
        "got: {err:?}"
    );
}

// HNO-011 — the account must exist
#[tokio::test]
async fn hno_011_upsert_holding_note_rejects_unknown_account() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;

    let err = svc
        .upsert_holding_note(
            "nonexistent-account",
            asset_id.clone(),
            "orphan".to_string(),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(&err, AccountError::AccountNotFound { account_id } if account_id == "nonexistent-account"),
        "got: {err:?}"
    );
}

// FEE-043 — advance_fee_schedule_cursor writes the FeeCatchUpRepository (a record of its
// own) and leaves the FeeSchedule row as it is.
#[tokio::test]
async fn advance_fee_schedule_cursor_writes_the_fee_catch_up_repository() {
    let mut mock_catch_up = MockFeeCatchUpRepository::new();
    mock_catch_up
        .expect_upsert()
        .withf(|position: &FeeCatchUpPosition| {
            position.account_id == "acc-1"
                && position.asset_id == "asset-1"
                && position.last_applied_period == "2026-08-31"
        })
        .once()
        .returning(Ok);

    let svc = AccountService::new(
        Box::new(MockAccountRepository::new()),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    )
    .with_fee_catch_up_repo(Box::new(mock_catch_up));

    svc.advance_fee_schedule_cursor("acc-1", "asset-1", "2026-08-31".to_string())
        .await
        .unwrap();
}

// ACC-006A — deleting an account removes its children by name (transactions here; holding
// notes and fee schedules follow the same shape), not by the database's cascade alone.
#[tokio::test]
async fn delete_removes_the_account_s_transactions() {
    let mut mock_ar = MockAccountRepository::new();
    mock_ar.expect_delete_in().returning(|_, _| Ok(()));

    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_delete_all_of_account_in()
        .withf(|_, account_id: &str| account_id == "acc-1")
        .once()
        .returning(|_, _| Ok(()));

    let svc = AccountService::new(
        Box::new(mock_ar),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );

    svc.delete_in(&mut memory_unit().await, "acc-1")
        .await
        .unwrap();
}

/// Seeds the cash asset an account's cash holding refers to.
async fn seed_cash_asset_row(pool: &sqlx::Pool<sqlx::Sqlite>, currency: &str) {
    sqlx::query(
        "INSERT INTO assets (id, name, reference, asset_class, category_id, currency, risk_level)
         VALUES (?, ?, ?, 'Cash', 'default-uncategorized', ?, 1)",
    )
    .bind(crate::core::cash::system_cash_asset_id(currency))
    .bind(format!("Cash {currency}"))
    .bind(currency)
    .bind(currency)
    .execute(pool)
    .await
    .expect("seed cash asset row");
}

// DIV-045B (#734, from #852) — a dividend the ledger already holds dated before any
// holding does not refuse a replacement with a transfer: the unheld dividends are read
// before the four are taken out.
#[tokio::test]
async fn div_045b_a_dividend_already_before_any_holding_does_not_refuse_a_replacement() {
    let pool = make_pool().await;
    let (svc, asset_id) = setup(&pool).await;
    seed_cash_asset_row(&pool, "EUR").await;
    let mut ids = Vec::new();
    let mut accounts = Vec::new();
    for name in ["Sending", "Receiving"] {
        let account = svc
            .create(name.into(), String::new(), "EUR".into(), false)
            .await
            .unwrap();
        seed_cash_for_account(&pool, &svc, &account.id, "EUR").await;
        accounts.push(account.id);
    }
    let (sending, receiving) = (&accounts[0], &accounts[1]);
    svc.record_deposit(sending, "2024-01-01".into(), micro(1_000), None)
        .await
        .unwrap();
    svc.buy_holding(
        sending,
        asset_id.clone(),
        "2024-01-02".into(),
        from_surface(micro(4)),
        micro(100),
        micro(1),
        0,
        None,
        None,
    )
    .await
    .unwrap();
    ids.push(
        svc.sell_holding(
            sending,
            asset_id.clone(),
            "2024-04-01".into(),
            from_surface(micro(4)),
            micro(150),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap()
        .id,
    );
    ids.push(
        svc.record_withdrawal(sending, "2024-04-02".into(), micro(600), None)
            .await
            .unwrap()
            .id,
    );
    ids.push(
        svc.record_deposit(receiving, "2024-02-01".into(), micro(600), None)
            .await
            .unwrap()
            .id,
    );
    ids.push(
        svc.buy_holding(
            receiving,
            asset_id.clone(),
            "2024-02-02".into(),
            from_surface(micro(4)),
            micro(150),
            micro(1),
            0,
            None,
            None,
        )
        .await
        .unwrap()
        .id,
    );
    sqlx::query(
        "INSERT INTO transactions (id, account_id, asset_id, transaction_type, date, quantity,
             unit_price, exchange_rate, fees, total_amount, dividend_amount, note, realized_pnl,
             created_at)
         VALUES ('tx-unheld', ?, ?, 'Dividend', '2024-01-10', 0, 1000000, 1000000, 0,
             4000000, 4000000, NULL, NULL, '2024-01-10T10:00:00Z')",
    )
    .bind(receiving)
    .bind(&asset_id)
    .execute(&pool)
    .await
    .expect("seed a dividend dated before any holding");

    svc.preview_replacement(
        &ids,
        sending,
        receiving,
        asset_id,
        "2024-04-01".into(),
        from_surface(micro(4)),
        from_surface(micro(4)),
        micro(1),
    )
    .await
    .expect("a dividend already before any holding refuses nothing");
}

// No rule — an account whose stored name already clashes stays editable. This test isolates the service guard on a mock repository; the schema side
// (duplicate names coexisting) is covered by the repository tests.
#[tokio::test]
async fn update_accepts_editing_other_fields_when_the_unchanged_name_already_clashes() {
    let mut mock_repo = MockAccountRepository::new();
    mock_repo.expect_get_by_id().returning(|_| {
        Ok(Some(Account::restore(
            "account-1".into(),
            "Livret A".into(),
            String::new(),
            "EUR".into(),
            false,
        )))
    });
    // Another account ("account-clash") already holds this exact
    // name. The name being submitted is unchanged from the edited account's own name.
    mock_repo.expect_find_by_name().returning(|_, _| {
        Ok(Some(Account::restore(
            "account-clash".into(),
            "Livret A".into(),
            String::new(),
            "EUR".into(),
            false,
        )))
    });
    mock_repo.expect_update().returning(Ok);
    let svc = AccountService::new(
        Box::new(mock_repo),
        Box::new(MockHoldingRepository::new()),
        Box::new(MockTransactionRepository::new()),
    );

    let result = svc
        .update(
            "account-1".into(),
            "Livret A".into(), // unchanged name — still clashes with account-clash
            "Fortuneo".into(), // only the bank name changes
            "EUR".into(),
            false,
        )
        .await;
    assert!(
        result.is_ok(),
        "editing other fields of a clashing-named account must be accepted, got {result:?}"
    );
}

// ACC-003 — changing the name TO one another account already holds is still rejected:
// the guard binds the name being set.
#[tokio::test]
async fn update_still_rejects_changing_the_name_to_one_another_account_holds() {
    let pool = make_pool().await;
    let svc = AccountService::new(
        Box::new(SqliteAccountRepository::new(pool.clone())),
        Box::new(SqliteHoldingRepository::new(pool.clone())),
        Box::new(SqliteTransactionRepository::new(pool.clone())),
    );
    svc.create("Existing".into(), String::new(), "EUR".into(), false)
        .await
        .unwrap();
    let renaming = svc
        .create("Renaming".into(), String::new(), "EUR".into(), false)
        .await
        .unwrap();

    let result = svc
        .update(
            renaming.id,
            "Existing".into(),
            String::new(),
            "EUR".into(),
            false,
        )
        .await;
    assert!(matches!(result, Err(AccountError::NameAlreadyExists)));
}
