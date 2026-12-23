//! Deleting and archiving an asset: refused while the portfolio still needs it.
//!
//! Exercises the full stack: the use cases, the services as the application builds them, a real
//! in-memory database. The portfolio is invented data.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::AccountError;
use folioneer_lib::use_cases::portfolio::archive_asset::{
    ArchiveAssetError, ArchiveAssetTask, ArchiveAssetUseCase,
};
use folioneer_lib::use_cases::portfolio::delete_asset::{
    DeleteAssetError, DeleteAssetTask, DeleteAssetUseCase,
};
use portfolio::Portfolio;
use std::sync::Arc;

fn deletion(p: &Portfolio) -> DeleteAssetUseCase {
    DeleteAssetUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
}

fn archiving(p: &Portfolio) -> ArchiveAssetUseCase {
    ArchiveAssetUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service) as _,
    )
}

/// A stock of which the account bought 10 and sold `sold`.
async fn traded(p: &Portfolio, sold: i64) -> String {
    let account = p.account("Broker", "EUR").await;
    let stock = p.stock("ACM", "EUR").await;
    p.opened(&account, &stock, "2024-01-02", 10, 50).await;
    if sold > 0 {
        p.sold(&account, &stock, "2024-02-01", sold, 60).await;
    }
    stock
}

/// Whether the asset is archived; `None` once it is deleted.
async fn archived(p: &Portfolio, asset: &str) -> Option<bool> {
    let found = p.services.asset_service.get_asset_by_id(asset).await;
    found.expect("asset").map(|asset| asset.is_archived)
}

// An asset that was never in an account is deleted; one with a transaction is kept, even once
// nothing of it is held.
#[tokio::test]
async fn an_asset_with_a_transaction_is_not_deleted() {
    let p = Portfolio::new().await;
    let unused = p.stock("BLT", "EUR").await;
    deletion(&p).delete_asset(&unused).await.expect("deleted");
    assert_eq!(archived(&p, &unused).await, None);

    let sold_out = traded(&p, 10).await;
    let refused = deletion(&p).delete_asset(&sold_out).await;
    assert!(
        matches!(
            refused,
            Err(DeleteAssetError::Application(
                DeleteAssetTask::ExistingTransactions
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(archived(&p, &sold_out).await, Some(false));
}

// An asset an account still holds is not archived; once all of it is sold, it is.
#[tokio::test]
async fn an_asset_still_held_is_not_archived() {
    let p = Portfolio::new().await;
    let held = traded(&p, 4).await;
    let refused = archiving(&p).archive_asset(&held).await;
    assert!(
        matches!(
            refused,
            Err(ArchiveAssetError::Application(
                ArchiveAssetTask::ActiveHoldings
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(archived(&p, &held).await, Some(false));

    let p = Portfolio::new().await;
    let sold_out = traded(&p, 10).await;
    archiving(&p)
        .archive_asset(&sold_out)
        .await
        .expect("archived");
    assert_eq!(archived(&p, &sold_out).await, Some(true));
}

// What the accounts hold cannot be read: the asset stays as it is.
#[tokio::test]
async fn an_asset_stays_when_the_accounts_cannot_be_read() {
    let p = Portfolio::new().await;
    let stock = p.stock("ACM", "EUR").await;
    p.damaged("holdings").await;
    p.damaged("transactions").await;
    let archiving = archiving(&p).archive_asset(&stock).await;
    assert!(
        matches!(
            archiving,
            Err(ArchiveAssetError::Account(AccountError::DatabaseError))
        ),
        "{archiving:?}"
    );
    let deletion = deletion(&p).delete_asset(&stock).await;
    assert!(
        matches!(
            deletion,
            Err(DeleteAssetError::Account(AccountError::DatabaseError))
        ),
        "{deletion:?}"
    );
    assert_eq!(archived(&p, &stock).await, Some(false));
}
