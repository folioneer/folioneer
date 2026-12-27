//! The realized results that follow a change made before them (SEL-S1 to SEL-S4, SEL-039).

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::CorrectionTerms;
use folioneer_lib::context::account::TradeOp;
use folioneer_lib::context::account::TransferTerms;
use std::sync::Arc;

use folioneer_lib::context::account::{EntryDate, FractionEntry, WriteOffReason};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::share_exchange::{
    ShareExchangeRequest, ShareExchangeUseCase,
};
use portfolio::Portfolio;

const MICRO: i64 = 1_000_000;

fn day(date: &str) -> EntryDate {
    EntryDate::on_the_day(date.parse().expect("a date written YYYY-MM-DD"))
}

fn units(count: i64) -> i64 {
    from_surface(count * MICRO)
}

/// An account in euros with cash enough, and a stock in euros.
struct Held {
    p: Portfolio,
    account: String,
    asset: String,
}

impl Held {
    async fn new() -> Self {
        let p = Portfolio::new().await;
        let account = p
            .services
            .account_service
            .create("Broker".into(), String::new(), "EUR".into(), true)
            .await
            .expect("an account with management fees")
            .id;
        let asset = p.stock("ARDENT", "EUR").await;
        let held = Self { p, account, asset };
        held.funded(&held.account).await;
        held
    }

    async fn funded(&self, account: &str) {
        folioneer_lib::use_cases::transaction::cash::CashUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
        )
        .record_deposit(account, day("2024-01-01"), 10_000 * MICRO, None)
        .await
        .expect("deposit");
    }

    /// `count` shares bought at `price` each; the purchase's id.
    async fn bought(&self, date: &str, count: i64, price: i64) -> String {
        self.p
            .services
            .account_service
            .buy_holding(
                &self.account,
                TradeOp {
                    asset_id: self.asset.clone(),
                    date: day(date),
                    quantity: units(count),
                    unit_price: price * MICRO,
                    exchange_rate: MICRO,
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("purchase")
            .id
    }

    /// `count` shares sold at `price` each in `account`; the sale's id.
    async fn sold_in(&self, account: &str, date: &str, count: i64, price: i64) -> String {
        self.p
            .services
            .account_service
            .sell_holding(
                account,
                TradeOp {
                    asset_id: self.asset.clone(),
                    date: day(date),
                    quantity: units(count),
                    unit_price: price * MICRO,
                    exchange_rate: MICRO,
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("sale")
            .id
    }

    async fn sold(&self, date: &str, count: i64, price: i64) -> String {
        self.sold_in(&self.account, date, count, price).await
    }

    /// The result stored on a transaction, in whole units.
    async fn result_of(&self, id: &str) -> i64 {
        self.p
            .services
            .account_service
            .get_transaction_by_id(id)
            .await
            .expect("read")
            .expect("transaction")
            .realized_pnl
            .expect("a realized result")
            / MICRO
    }
}

#[tokio::test]
async fn sel_s1_an_old_purchase_found_after_a_sale_moves_its_result() {
    let held = Held::new().await;
    held.bought("2024-06-10", 10, 20).await;
    let sale = held.sold("2024-09-01", 5, 30).await;
    assert_eq!(held.result_of(&sale).await, 50);

    held.bought("2024-05-02", 10, 10).await;

    assert_eq!(held.result_of(&sale).await, 75);
}

#[tokio::test]
async fn sel_s2_a_purchase_that_comes_after_the_sale_leaves_its_result() {
    let held = Held::new().await;
    held.bought("2024-01-10", 10, 20).await;
    let sale = held.sold("2024-03-01", 5, 30).await;

    held.bought("2024-04-01", 10, 40).await;

    assert_eq!(held.result_of(&sale).await, 50);
}

#[tokio::test]
async fn sel_s3_free_shares_forgotten_before_a_sale_move_its_result() {
    let held = Held::new().await;
    held.bought("2024-01-10", 10, 20).await;
    let sale = held.sold("2024-09-01", 5, 12).await;
    assert_eq!(held.result_of(&sale).await, -40);

    held.p
        .services
        .account_service
        .record_free_shares(
            &held.account,
            held.asset.clone(),
            day("2024-03-03"),
            units(10),
            None,
        )
        .await
        .expect("free shares");

    assert_eq!(held.result_of(&sale).await, 10);
    let account = held
        .p
        .services
        .account_service
        .account_to_record_in(&held.account)
        .await;
    let holdings = account.expect("the account").holdings;
    let holding = holdings
        .iter()
        .find(|holding| holding.asset_id == held.asset);
    let holding = holding.expect("the holding");
    assert_eq!(holding.quantity, units(15));
}

#[tokio::test]
async fn sel_s4_a_purchase_corrected_after_its_shares_moved_moves_the_sale_there() {
    let held = Held::new().await;
    let service = &held.p.services.account_service;
    let broker = held.p.account("Broker 2", "EUR").await;
    let purchase = held.bought("2024-01-10", 10, 20).await;
    service
        .record_transfer(
            &held.account,
            &broker,
            held.asset.clone(),
            TransferTerms {
                date: day("2024-02-01"),
                quantity_sent: units(10),
                quantity_received: units(10),
                exchange_rate: MICRO,
                note: None,
            },
        )
        .await
        .expect("transfer");
    let sale = held.sold_in(&broker, "2024-03-01", 5, 30).await;
    assert_eq!(held.result_of(&sale).await, 50);

    service
        .correct_transaction(
            &held.account,
            &purchase,
            CorrectionTerms {
                date: day("2024-01-10"),
                quantity: units(10),
                unit_price: 10 * MICRO,
                exchange_rate: MICRO,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("correction");

    assert_eq!(held.result_of(&sale).await, 100);
}

/// What takes units out between two purchases changes the average the later sale takes.
#[tokio::test]
async fn sel_039_a_sale_a_write_off_and_a_fee_recorded_before_a_sale_move_its_result() {
    for recorded in ["sale", "write-off", "fee"] {
        let held = Held::new().await;
        let service = &held.p.services.account_service;
        held.bought("2024-01-10", 10, 20).await;
        held.bought("2024-03-01", 5, 10).await;
        let sale = held.sold("2024-09-01", 5, 30).await;
        assert_eq!(held.result_of(&sale).await, 66, "{recorded}");

        let (asset, date) = (held.asset.clone(), day("2024-02-01"));
        match recorded {
            "sale" => {
                held.sold("2024-02-01", 5, 25).await;
            }
            "write-off" => {
                service
                    .record_write_off(
                        &held.account,
                        asset,
                        date,
                        units(5),
                        WriteOffReason::Lost,
                        None,
                    )
                    .await
                    .expect("write-off");
            }
            _ => {
                service
                    .record_management_fee_entry(
                        &held.account,
                        asset,
                        date,
                        Some(50 * MICRO),
                        None,
                        None,
                    )
                    .await
                    .expect("fee");
            }
        }

        // The fee takes units and leaves their cost: 25.00 a share, not 15.00.
        let expected = if recorded == "fee" { 25 } else { 75 };
        assert_eq!(held.result_of(&sale).await, expected, "{recorded}");
    }
}

#[tokio::test]
async fn sel_039_a_split_moves_the_sale_after_it_and_not_the_one_before() {
    let held = Held::new().await;
    held.bought("2024-01-10", 10, 20).await;
    let before = held.sold("2024-02-01", 2, 25).await;
    let sale = held.sold("2024-09-01", 5, 30).await;

    held.p
        .services
        .account_service
        .record_split(
            &held.account,
            held.asset.clone(),
            day("2024-03-01"),
            2 * MICRO,
            None,
        )
        .await
        .expect("split");

    assert_eq!(held.result_of(&sale).await, 100);
    assert_eq!(held.result_of(&before).await, 10);
}

#[tokio::test]
async fn sel_039_a_later_write_off_and_a_later_fraction_follow_too() {
    let held = Held::new().await;
    let service = &held.p.services.account_service;
    held.bought("2024-06-10", 10, 20).await;
    let write_off = service
        .record_write_off(
            &held.account,
            held.asset.clone(),
            day("2024-09-01"),
            units(4),
            WriteOffReason::Lost,
            None,
        )
        .await
        .expect("write-off")
        .id;
    let fraction = service
        .record_fraction(
            &held.account,
            FractionEntry {
                asset_id: held.asset.clone(),
                date: day("2024-09-02"),
                quantity: from_surface(MICRO / 5),
                cash: 10 * MICRO,
                operation_group_id: None,
                operation_id: None,
                note: None,
            },
        )
        .await
        .expect("fraction")
        .id;
    assert_eq!(held.result_of(&write_off).await, -80);
    assert_eq!(held.result_of(&fraction).await, 6);

    held.bought("2024-05-02", 10, 10).await;

    assert_eq!(held.result_of(&write_off).await, -60);
    assert_eq!(held.result_of(&fraction).await, 7);
}

#[tokio::test]
async fn sel_039_a_purchase_removed_moves_the_sale_after_it() {
    let held = Held::new().await;
    let old = held.bought("2024-05-02", 10, 10).await;
    held.bought("2024-06-10", 10, 20).await;
    let sale = held.sold("2024-09-01", 5, 30).await;
    assert_eq!(held.result_of(&sale).await, 75);

    held.p
        .services
        .account_service
        .cancel_transaction(&held.account, &old)
        .await
        .expect("removal");

    assert_eq!(held.result_of(&sale).await, 50);
}

/// What the shares received cost follows what the shares given did (SHX-025), and the sale of
/// the shares received follows it.
#[tokio::test]
async fn sel_039_an_exchange_carries_the_change_to_the_sale_of_what_it_gave() {
    let mut held = Held::new().await;
    held.bought("2024-06-10", 10, 20).await;
    let bolt = held.p.stock("BOLT", "EUR").await;
    ShareExchangeUseCase::new(
        Arc::clone(&held.p.services.account_service),
        Arc::clone(&held.p.services.asset_service) as _,
        Arc::clone(&held.p.services.currency_service),
    )
    .record_share_exchange(
        &held.account,
        ShareExchangeRequest {
            asset_given_id: held.asset.clone(),
            asset_received_id: bolt.clone(),
            date: day("2024-07-01"),
            quantity_given: units(10),
            quantity_received: units(10),
            cash_paid: None,
            cash_rate: None,
            value_received: Some(20 * MICRO),
            value_rate: None,
            note: None,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        },
    )
    .await
    .expect("exchange");
    let ardent = std::mem::replace(&mut held.asset, bolt);
    let sale = held.sold("2024-09-01", 5, 30).await;
    assert_eq!(held.result_of(&sale).await, 50);

    held.asset = ardent;
    held.bought("2024-05-02", 10, 10).await;

    assert_eq!(held.result_of(&sale).await, 75);
}
