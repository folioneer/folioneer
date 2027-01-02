//! What the list of assets tells of each: its last price and what the accounts hold (AST-045).
//!
//! Exercises the full stack: the use cases, the services as the application builds them, a real
//! in-memory database. The portfolio is invented data.

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::asset::AssetError;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::asset_list::{AssetListLine, AssetListUseCase};
use folioneer_lib::use_cases::portfolio::profile_move::ProfileMoveUseCase;
use portfolio::Portfolio;
use std::sync::Arc;

async fn listed(p: &Portfolio) -> Result<Vec<AssetListLine>, AssetError> {
    AssetListUseCase::new(
        Arc::clone(&p.services.account_service),
        Arc::clone(&p.services.asset_service),
    )
    .get_asset_list()
    .await
}

/// What the list tells of `asset`.
async fn told_of(p: &Portfolio, asset: &str) -> AssetListLine {
    let list = listed(p).await.expect("the list");
    let told = list.into_iter().find(|line| line.asset_id == asset);
    told.expect("the asset's line")
}

/// The accounts that hold the asset, each with its quantity.
fn holders(told: &AssetListLine) -> Vec<(&str, &str)> {
    told.held_in
        .iter()
        .map(|held| (held.account_name.as_str(), held.quantity.as_str()))
        .collect()
}

#[tokio::test]
async fn ast_s14_one_asset_in_two_accounts() {
    let p = Portfolio::new().await;
    let pea = p.account("PEA", "EUR").await;
    let bank = p.account("bank", "EUR").await;
    let ardent = p.stock("ARD", "EUR").await;
    p.opened(&pea, &ardent, "2024-01-02", 20, 50).await;
    opened_with_11_and_a_half(&p, &bank, &ardent).await;
    p.sold(&bank, &ardent, "2024-02-01", 5, 60).await;

    let told = told_of(&p, &ardent).await;

    assert_eq!(told.quantity.as_deref(), Some("26.5"));
    assert_eq!(holders(&told), [("bank", "6.5"), ("PEA", "20")]);
}

/// 11.5 of the asset brought into the account at 50.00 each.
async fn opened_with_11_and_a_half(p: &Portfolio, account: &str, asset: &str) {
    let opening = p.services.account_service.open_holding(
        account,
        asset.into(),
        EntryDate::on_the_day("2024-01-02".parse().expect("a date")),
        from_surface(11_500_000),
        575_000_000,
        1_000_000,
    );
    opening.await.expect("opening balance");
}

#[tokio::test]
async fn ast_s18_an_archived_asset_held() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARD", "EUR").await;
    p.priced(&ardent, "2024-01-02", 40.0).await;
    let assets = &p.services.asset_service;
    assets.seed_cash_asset("EUR").await.expect("cash");
    assets.archive_asset(&ardent).await.expect("archived");
    p.bought(&account, &ardent, "2024-02-01", 10, 50).await;

    let told = told_of(&p, &ardent).await;

    assert_eq!(told.quantity.as_deref(), Some("10"));
    assert!(told.last_price.is_some());
}

// AST-045 — the last price is the latest by date, each asset's its own; the lines are by name.
#[tokio::test]
async fn ast_045_each_line_has_its_own_latest_price_and_the_lines_are_by_name() {
    let p = Portfolio::new().await;
    let zinc = p.stock("zinc", "EUR").await;
    let ardent = p.stock("Ardent", "EUR").await;
    let bare = p.stock("Bare", "EUR").await;
    p.priced(&zinc, "2024-06-03", 70.0).await;
    p.priced(&zinc, "2024-01-02", 60.0).await;
    p.priced(&ardent, "2024-03-04", 12.5).await;

    let list = listed(&p).await.expect("the list");
    let told: Vec<_> = list
        .iter()
        .map(|line| (line.asset_id.as_str(), line.last_price))
        .collect();

    let expected = [
        (ardent.as_str(), Some(12_500_000)),
        (bare.as_str(), None),
        (zinc.as_str(), Some(70_000_000)),
    ];
    assert_eq!(told, expected);
}

#[tokio::test]
async fn ast_s15_held_in_another_profile() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.crypto("ARD", "EUR").await;
    p.opened(&account, &ardent, "2024-01-02", 5, 50).await;
    p.priced(&ardent, "2024-06-03", 70.0).await;
    let parents = p.services.profile_service.create("Parents").await;
    ProfileMoveUseCase::new(
        Arc::clone(&p.services.profile_service),
        Arc::clone(&p.services.account_service),
    )
    .move_account(&account, &parents.expect("profile").id)
    .await
    .expect("moved");

    let told = told_of(&p, &ardent).await;

    assert_eq!(told.quantity, None);
    assert!(told.held_in.is_empty());
    assert_eq!(told.last_price, Some(70_000_000));
    assert!(!told.price_outdated);
}

#[tokio::test]
async fn ast_s16_an_old_price_of_an_asset_sold() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.crypto("ARD", "EUR").await;
    p.opened(&account, &ardent, "2024-01-02", 10, 50).await;
    p.priced(&ardent, "2024-06-03", 70.0).await;
    let held = told_of(&p, &ardent).await;
    assert!(held.price_outdated, "held, its price of 2024 is outdated");

    p.sold(&account, &ardent, "2024-06-03", 10, 70).await;
    let told = told_of(&p, &ardent).await;

    assert_eq!(told.last_price, Some(70_000_000));
    let date = told.last_price_date.expect("its date").to_string();
    assert_eq!(date, "2024-06-03");
    assert!(!told.price_outdated);
    assert_eq!(told.quantity, None);
}

// AST-045 — cash has no price; what the accounts hold of it is told in its currency's units.
#[tokio::test]
async fn ast_045_cash_is_held_and_has_no_price() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    p.services
        .asset_service
        .seed_cash_asset("EUR")
        .await
        .expect("cash");
    let deposit = p.services.account_service.record_deposit(
        &account,
        EntryDate::on_the_day("2024-01-02".parse().expect("a date")),
        3_420_150_000,
        None,
    );
    deposit.await.expect("deposit");

    let list = listed(&p).await.expect("the list");
    let cash = list.iter().find(|told| !told.held_in.is_empty());
    let cash = cash.expect("the cash's line");

    assert_eq!(cash.quantity.as_deref(), Some("3420.15"));
    assert_eq!((cash.last_price, cash.last_price_date), (None, None));
}

// AST-045 — what cannot be read is an error, never an asset without a price or a holder.
#[tokio::test]
async fn ast_045_a_list_that_cannot_be_read_is_refused() {
    for table in ["accounts", "holdings", "asset_prices", "assets"] {
        let p = Portfolio::new().await;
        p.account("Broker", "EUR").await;
        p.stock("ARD", "EUR").await;
        p.damaged(table).await;
        let refused = listed(&p).await;
        assert!(
            matches!(refused, Err(AssetError::DatabaseError)),
            "{table}: {refused:?}"
        );
    }
}
