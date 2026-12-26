//! AGT-072 / #1367 — an account a preview cannot read is refused, never told with a figure
//! made up: the average price of another method, or an asset with no name.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::{AccountError, Transaction, TransactionType};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::shared::{account_as_of, AccountAsOf};
use portfolio::Portfolio;

/// The account as a preview tells it, 10 units of `asset` bought at 5.00.
async fn told(p: &Portfolio, account: &str, asset: &str) -> Result<AccountAsOf, AccountError> {
    let date = EntryDate::on_the_day("2024-02-01".parse().expect("a date"));
    let purchase = Transaction::new(
        account.into(),
        asset.into(),
        TransactionType::Purchase,
        date,
        from_surface(10_000_000),
        5_000_000,
        1_000_000,
        0,
        50_000_000,
        None,
        None,
    )
    .expect("purchase");
    account_as_of(
        &p.services.account_service,
        &*p.services.asset_service,
        account,
        &[purchase],
        date.date(),
    )
    .await
}

#[tokio::test]
async fn agt_072_a_method_that_cannot_be_read_refuses_the_preview() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "EUR").await;
    let readable = told(&p, &account, &ardent).await.expect("told");
    assert_eq!(readable.holdings[0].average_price, 5_000_000);

    p.damaged("accounts").await;
    let refused = told(&p, &account, &ardent).await;
    assert!(
        matches!(refused, Err(AccountError::DatabaseError)),
        "{refused:?}"
    );
}

#[tokio::test]
async fn agt_072_an_asset_that_cannot_be_read_refuses_the_preview() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "EUR").await;
    p.damaged("assets").await;
    let refused = told(&p, &account, &ardent).await;
    assert!(
        matches!(refused, Err(AccountError::DatabaseError)),
        "{refused:?}"
    );
}

// A transaction always names an asset of the portfolio: one that is gone is a damaged file.
#[tokio::test]
async fn agt_072_an_asset_that_is_gone_refuses_the_preview() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let refused = told(&p, &account, "asset-gone").await;
    assert!(
        matches!(refused, Err(AccountError::DatabaseError)),
        "{refused:?}"
    );
}
