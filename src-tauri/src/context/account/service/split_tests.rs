use super::super::tests::{account_holding, make_pool, micro, setup};
use crate::context::account::domain::entered;
use crate::context::account::AccountError;
use crate::context::account::TradeOp;
use crate::shared::domain::quantity::from_surface;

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
        entered("2024-03-01"),
        2_000_000,
        None,
    )
    .await
    .unwrap();

    let err = svc
        .record_management_fee(
            &account.id,
            asset_id.clone(),
            entered("2024-02-01"),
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
        entered("2024-03-01"),
        4_000,
        None,
    )
    .await
    .unwrap();

    let fee = svc
        .record_management_fee_by_resulting_quantity(
            &account.id,
            asset_id.clone(),
            entered("2024-02-01"),
            from_surface(1),
            None,
        )
        .await
        .unwrap_err();
    let sale = svc
        .sell_holding(
            &account.id,
            TradeOp {
                asset_id: asset_id.clone(),
                date: entered("2024-02-01"),
                quantity: from_surface(1),
                unit_price: micro(60),
                exchange_rate: micro(1),
                fees: 0,
                total_amount: None,
                note: None,
            },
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
