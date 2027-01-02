//! Archiving an asset: refused while an account still holds it.
//!
//! Exercises the full stack: the use cases, the services as the application builds them, a real
//! in-memory database. The portfolio is invented data.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::AccountError;
use folioneer_lib::use_cases::portfolio::archive_asset::{
    ArchiveAssetError, ArchiveAssetTask, ArchiveAssetUseCase,
};
use folioneer_lib::use_cases::portfolio::profile_move::ProfileMoveUseCase;
use portfolio::Portfolio;
use std::sync::Arc;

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

/// Whether the asset is archived.
async fn archived(p: &Portfolio, asset: &str) -> bool {
    let found = p.services.asset_service.get_asset_by_id(asset).await;
    found.expect("read").expect("asset").is_archived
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
    assert!(!archived(&p, &held).await);

    let p = Portfolio::new().await;
    let sold_out = traded(&p, 10).await;
    archiving(&p)
        .archive_asset(&sold_out)
        .await
        .expect("archived");
    assert!(archived(&p, &sold_out).await);
}

// PFL-051C — held by an account of another profile, it is not archived from the profile in use.
#[tokio::test]
async fn pfl_051c_an_asset_held_in_another_profile_is_not_archived() {
    let p = Portfolio::new().await;
    let held = traded(&p, 4).await;
    let accounts = p.services.account_service.get_all().await;
    let theirs = &accounts.expect("accounts")[0].id;
    let parents = p.services.profile_service.create("Parents").await;
    ProfileMoveUseCase::new(
        Arc::clone(&p.services.profile_service),
        Arc::clone(&p.services.account_service),
    )
    .move_account(theirs, &parents.expect("profile").id)
    .await
    .expect("moved");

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
    assert!(!archived(&p, &held).await);
}

// What the accounts hold cannot be read: the asset stays as it is.
#[tokio::test]
async fn an_asset_stays_when_the_accounts_cannot_be_read() {
    let p = Portfolio::new().await;
    let stock = p.stock("ACM", "EUR").await;
    p.damaged("holdings").await;
    let archiving = archiving(&p).archive_asset(&stock).await;
    assert!(
        matches!(
            archiving,
            Err(ArchiveAssetError::Account(AccountError::DatabaseError))
        ),
        "{archiving:?}"
    );
    assert!(!archived(&p, &stock).await);
}
