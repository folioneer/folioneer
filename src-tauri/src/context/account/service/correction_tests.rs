use super::super::tests::{make_pool, micro, seed_cash_for_account, setup};
use crate::context::account::domain::entered;
use crate::context::account::AccountError;
use crate::shared::domain::quantity::from_surface;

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
            entered("2024-01-01"),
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
            entered("2024-01-01"),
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
        entered("2024-06-01"),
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
            entered("2024-01-01"),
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
            entered("2024-01-01"),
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
        entered("2024-01-01"),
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
