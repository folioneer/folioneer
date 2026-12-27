use super::super::tests::{
    account_holding, make_pool, micro, seed_cash_for_account, setup, SimulatedSaveError,
};
use crate::context::account::domain::entered;
use crate::context::account::TradeOp;
use crate::context::account::{
    Account, AccountError, AccountService, MockAccountRepository, MockHoldingRepository,
    MockTransactionRepository, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository,
};
use crate::context::account::{PaidIn, PaymentTerms};
use crate::core::SideEffectEventBus;
use crate::shared::domain::quantity::from_surface;
use std::sync::Arc;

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
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(10)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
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
            entered("2024-06-15"),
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
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(10)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();

    // Subscribe AFTER setup so only the free-shares event is observed.
    let mut rx = bus.subscribe();
    svc.record_free_shares(
        &account.id,
        asset_id.clone(),
        entered("2024-06-15"),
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
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(10)),
            unit_price: micro(100),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();

    // Subscribe AFTER setup so only the interest event is observed.
    let mut rx = bus.subscribe();
    svc.record_interest(
        &account.id,
        asset_id.clone(),
        entered("2024-06-15"),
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
            acc.record_deposit(entered("2024-01-01"), micro(1_000), None)
                .expect("seed deposit");
            acc.buy_holding(TradeOp {
                asset_id: "asset-1".to_string(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(5)),
                unit_price: micro(100),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            })
            .expect("seed buy");
            acc.pending_changes.clear();
            Ok(Some(acc))
        });
    mock_ar
        .expect_save_all()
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
            entered("2024-06-15"),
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
            PaymentTerms::new(entered("2024-02-01"), 1, PaidIn::new("USD", 500_000), None),
        )
        .await
        .unwrap_err();

    assert!(
        matches!(err, AccountError::TotalAmountNotPositive),
        "{err:?}"
    );
}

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
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(100)),
            unit_price: micro(50),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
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
            entered("2024-12-31"),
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
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-01-01"),
            quantity: from_surface(micro(100)),
            unit_price: micro(50),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();

    let tx = svc
        .record_interest(
            &account.id,
            asset_id.clone(),
            entered("2024-12-31"),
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
            entered("2024-12-31"),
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
            entered("2024-12-31"),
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
    svc.record_deposit(&account.id, entered("2024-01-01"), micro(1_000), None)
        .await
        .unwrap();

    svc.record_interest(
        &account.id,
        "system-cash-eur".to_string(),
        entered("2024-06-15"),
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
