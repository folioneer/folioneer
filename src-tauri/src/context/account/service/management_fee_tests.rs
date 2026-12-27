use super::super::tests::{
    enable_management_fees, make_pool, micro, seed_cash_for_account, setup, SimulatedSaveError,
};
use crate::context::account::domain::entered;
use crate::context::account::TradeOp;
use crate::context::account::{
    Account, AccountError, AccountService, MockAccountRepository, MockHoldingRepository,
    MockTransactionRepository,
};
use crate::shared::domain::quantity::from_surface;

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
            entered("2026-01-15"),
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

    // Record a 1% management fee (1_000_000 micro-percent).
    // Expected removed qty = floor(100_000_000 × 1_000_000 / 100_000_000) = 1_000_000 (1 unit).
    let tx = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            entered("2024-06-30"),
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
        .expect("holding must exist after buy")
        .clone();
    let cost_basis_before =
        holding_before.quantity as i128 * holding_before.average_price as i128 / 100_000_000;

    // Record a 1% management fee — removes floor(100 × 1%) = 1 unit.
    svc.record_management_fee(
        &account.id,
        asset_id.clone(),
        entered("2024-06-30"),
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
            entered("2024-06-30"),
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
            entered("2024-06-30"),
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
            entered("2024-06-30"),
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
            acc.record_deposit(entered("2024-01-01"), micro(1_000), None)
                .expect("seed deposit");
            acc.buy_holding(TradeOp {
                asset_id: "asset-1".to_string(),
                date: entered("2024-01-01"),
                quantity: from_surface(micro(10)),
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
        .record_management_fee(
            "any-id",
            "asset-1".to_string(),
            entered("2024-06-30"),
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
    svc.sell_holding(
        &account.id,
        TradeOp {
            asset_id: asset_id.clone(),
            date: entered("2024-03-01"),
            quantity: from_surface(micro(100)),
            unit_price: micro(60),
            exchange_rate: micro(1),
            fees: 0,
            total_amount: None,
            note: None,
        },
    )
    .await
    .unwrap();

    // A 10% fee on 2024-02-01 would remove 10 units, leaving 90 — the later
    // 2024-03-01 sell of 100 can then no longer source its quantity.
    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            entered("2024-02-01"),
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
