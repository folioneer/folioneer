use super::super::tests::{make_pool, micro, seed_cash_for_account, SimulatedSaveError};
use crate::context::account::domain::entered;
use crate::context::account::{
    Account, AccountError, AccountService, Holding, MockAccountRepository, MockHoldingRepository,
    MockTransactionRepository, SqliteAccountRepository, SqliteHoldingRepository,
    SqliteTransactionRepository, Transaction,
};
use crate::core::{Event, SideEffectEventBus};
use std::sync::Arc;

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
    svc.record_deposit(&account.id, entered("2020-02-01"), 50_000_000, None)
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
    svc.record_withdrawal(&account.id, entered("2020-02-01"), 100_000_000, None)
        .await
        .unwrap();
    let event = rx
        .drain()
        .pop()
        .expect("TransactionUpdated event not received within 200ms");
    assert_eq!(event, Event::TransactionUpdated);
}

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
        .record_deposit("acc", entered("2020-01-01"), 0, None)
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
        .record_deposit("missing", entered("2020-01-01"), 100, None)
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
        .record_deposit("acc", entered("2020-01-01"), 100, None)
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
        .expect_save_all()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_deposit("acc", entered("2020-01-01"), 100, None)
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
        .record_withdrawal("acc", entered("2020-01-01"), 0, None)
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
        .record_withdrawal("missing", entered("2020-01-01"), 100, None)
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
        .record_withdrawal("acc", entered("2020-01-01"), 100, None)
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
                entered("2020-01-01"),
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
        .expect_save_all()
        .once()
        .returning(|_| Err(SimulatedSaveError.into()));
    let svc = mock_cash_svc(mock_ar);
    let err = svc
        .record_withdrawal("acc", entered("2020-02-01"), micro(100), None)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}
