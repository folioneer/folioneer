use super::super::tests::{known_account_repo, SimulatedSaveError};
use crate::context::account::domain::entered;
use crate::context::account::{
    AccountError, AccountService, MockHoldingRepository, MockTransactionRepository, Transaction,
};
use crate::shared::domain::iso_date::day;
use crate::shared::domain::quantity::from_surface;

// TDI-010 — a valid date over an empty history yields an empty snapshot.
#[tokio::test]
async fn holding_snapshot_as_of_returns_empty_for_an_account_with_no_transactions() {
    let mut mock_tr = MockTransactionRepository::new();
    mock_tr
        .expect_get_by_account_asset()
        .once()
        .returning(|_, _| Ok(vec![]));
    let svc = AccountService::new(
        Box::new(known_account_repo()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let snap = svc
        .holding_snapshot_as_of("acc-1", "asset-1", day("2024-07-01"))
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
        entered("2024-06-01"),
        100_000_000,
        None,
    )
    .expect("deposit");
    let purchase = Transaction::new(
        "acc-1".to_string(),
        "asset-1".to_string(),
        crate::context::account::TransactionType::Purchase,
        entered("2024-06-05"),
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
        Box::new(known_account_repo()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );

    let snap = svc
        .holding_snapshot_as_of("acc-1", &cash, day("2024-07-01"))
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
        Box::new(known_account_repo()),
        Box::new(MockHoldingRepository::new()),
        Box::new(mock_tr),
    );
    let err = svc
        .holding_snapshot_as_of("acc-1", "asset-1", day("2024-07-01"))
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError));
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
        Box::new(known_account_repo()),
        Box::new(mock_hr),
        Box::new(MockTransactionRepository::new()),
    );
    let err = svc.get_holdings_for_account("any-id").await.unwrap_err();
    assert!(matches!(err, AccountError::DatabaseError), "got: {err:?}");
}
