use super::super::tests::{
    make_pool, micro, seed_cash_for_account, setup, setup_service, SimulatedSaveError,
};
use super::*;
use crate::context::account::{
    Account, AccountError, AccountService, MockAccountRepository, MockHoldingRepository,
    MockTransactionRepository,
};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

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
            day("2024-01-01"),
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
        day("2024-01-01"),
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
            day("2024-06-01"),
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
        day("2024-01-01"),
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
        day("2024-06-01"),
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
            acc.record_deposit(day("2020-01-01"), 1_000_000_000_000, None)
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
// loaded_to_write.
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
            day("2024-01-01"),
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
        day("2024-01-01"),
        from_surface(micro(2)),
        micro(200),
    )
    .await
    .unwrap();

    // Purchase: 2 units @ 100 → total = 200
    svc.buy_holding(
        &account.id,
        asset_id.clone(),
        day("2024-02-01"),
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
        day("2023-01-01"),
        from_surface(micro(1)),
        micro(100),
    )
    .await
    .unwrap();
    svc.open_holding(
        &account.id,
        asset_id.clone(),
        day("2023-06-01"),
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
