//! The total return of a holding once a part of it is gone: which of the dividends received
//! still count for what is held (DIV-071, DIV-074 to DIV-077, DIV-S5 to DIV-S12).

#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::context::account::{
    CostBasisMethod, EntryDate, PaidIn, PaymentTerms, ShareExchangeEntry, TransferTerms,
    WriteOffReason,
};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::account_details::{
    AccountDetailsResponse, AccountDetailsUseCase,
};
use portfolio::Portfolio;
use std::sync::Arc;

const EURO: i64 = 1_000_000;

fn on(date: &str) -> EntryDate {
    EntryDate::on_the_day(day(date))
}

fn shares(count: i64) -> i64 {
    from_surface(count * EURO)
}

/// An account in euros, and Cascade.
struct Held {
    p: Portfolio,
    account: String,
    cascade: String,
}

impl Held {
    /// 10 shares of Cascade that cost 1 000.00 €, worth as much, which paid 100.00 € since.
    async fn ten_shares_that_paid_a_hundred() -> Self {
        let held = Self::none_yet().await;
        held.bought("2024-01-10", 10, 100).await;
        held.paid("2024-06-10", 100).await;
        held
    }

    async fn none_yet() -> Self {
        let p = Portfolio::new().await;
        let cash = p.services.asset_service.seed_cash_asset("EUR").await;
        cash.expect("the cash line");
        let account = p
            .services
            .account_service
            .create("Bank".into(), String::new(), "EUR".into(), true)
            .await
            .expect("an account with management fees")
            .id;
        let cascade = p.stock("Cascade", "EUR").await;
        p.priced(&cascade, "2024-01-01", 100.0).await;
        Self {
            p,
            account,
            cascade,
        }
    }

    async fn bought(&self, date: &str, count: i64, price: i64) {
        let (account, asset) = (&self.account, &self.cascade);
        self.p.opened(account, asset, date, count, price).await;
    }

    async fn sold(&self, date: &str, count: i64, price: i64) {
        let (account, asset) = (&self.account, &self.cascade);
        self.p.sold(account, asset, date, count, price).await;
    }

    async fn paid(&self, date: &str, euros: i64) {
        self.p
            .services
            .account_service
            .record_dividend(
                &self.account,
                self.cascade.clone(),
                PaymentTerms::new(on(date), euros * EURO, PaidIn::new("EUR", EURO), None),
            )
            .await
            .expect("a dividend");
    }

    /// A management fee that leaves `left` shares.
    async fn fee(&self, date: &str, left: i64) {
        self.p
            .services
            .account_service
            .record_management_fee_by_resulting_quantity(
                &self.account,
                self.cascade.clone(),
                on(date),
                shares(left),
                None,
            )
            .await
            .expect("a fee");
    }

    async fn page(&self, account: &str, as_of: Option<&str>) -> AccountDetailsResponse {
        AccountDetailsUseCase::new(
            Arc::clone(&self.p.services.account_service),
            Arc::clone(&self.p.services.asset_service) as _,
            Arc::clone(&self.p.services.currency_service),
        )
        .get_account_details(account, as_of.map(day))
        .await
        .expect("the account's page")
    }

    /// The asset's total return in the account, in hundredths of a percent, and the dividends
    /// it received there, in whole units.
    async fn told(&self, account: &str, asset: &str, as_of: Option<&str>) -> (i64, i64) {
        let page = self.page(account, as_of).await;
        let line = page.holdings.iter().find(|line| line.asset_id == asset);
        let line = line.expect("the asset is held");
        let total_return = line.total_return_pct.expect("a total return");
        (total_return / 10_000, line.dividends_received / EURO)
    }

    async fn cascade(&self) -> (i64, i64) {
        self.told(&self.account, &self.cascade, None).await
    }
}

#[tokio::test]
async fn div_s5_half_of_the_shares_sold_leaves_the_total_return_as_it_was() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    assert_eq!(held.cascade().await, (1_000, 100));
    held.sold("2024-09-10", 5, 100).await;
    assert_eq!(held.cascade().await, (1_000, 100));
}

#[tokio::test]
async fn div_s6_sold_out_then_bought_again_counts_nothing_of_before() {
    let held = Held::none_yet().await;
    held.bought("2024-01-10", 5, 100).await;
    held.paid("2024-06-10", 100).await;
    held.sold("2024-09-10", 5, 100).await;
    held.bought("2026-03-10", 10, 100).await;
    assert_eq!(held.cascade().await, (0, 100));
    let day_before = held
        .told(&held.account, &held.cascade, Some("2024-09-09"))
        .await;
    assert_eq!(day_before, (2_000, 100));
}

#[tokio::test]
async fn div_s7_a_dividend_paid_after_the_sale_never_counts() {
    let held = Held::none_yet().await;
    held.bought("2024-01-10", 10, 100).await;
    held.sold("2024-09-10", 10, 100).await;
    held.paid("2024-09-24", 40).await;
    held.bought("2026-03-10", 10, 100).await;
    assert_eq!(held.cascade().await, (0, 40));
    let page = held.page(&held.account, None).await;
    let cash = page.holdings.iter().find(|line| line.cost_basis == 0);
    let cash = cash.expect("the cash line");
    assert_eq!(cash.quantity, "1040");
}

// DIV-076 — what comes in brings no dividend with it.
#[tokio::test]
async fn div_s8_half_of_the_shares_moved_bring_no_dividend_with_them() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    let broker = held.p.account("Broker", "EUR").await;
    held.p
        .services
        .account_service
        .record_transfer(
            &held.account,
            &broker,
            held.cascade.clone(),
            TransferTerms {
                date: on("2024-09-10"),
                quantity_sent: shares(5),
                quantity_received: shares(5),
                exchange_rate: EURO,
                note: None,
            },
        )
        .await
        .expect("a transfer");
    assert_eq!(held.cascade().await, (1_000, 100));
    assert_eq!(held.told(&broker, &held.cascade, None).await, (0, 0));
}

#[tokio::test]
async fn div_s9_a_spin_off_takes_its_share_of_the_dividends_with_the_cost() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    let brook = held.p.stock("Brook", "EUR").await;
    held.p
        .services
        .account_service
        .record_share_exchange(
            &held.account,
            ShareExchangeEntry {
                asset_given_id: held.cascade.clone(),
                asset_received_id: brook.clone(),
                given_currency: "EUR".into(),
                received_currency: "EUR".into(),
                date: on("2024-09-10"),
                quantity_given: 0,
                quantity_received: shares(10),
                cash_paid: None,
                value_received: None,
                value_rate: EURO,
                note: None,
                spin_off: true,
                spin_off_percentage: Some(20_000_000),
                fraction: None,
            },
        )
        .await
        .expect("a spin-off");
    held.p.priced(&held.cascade, "2024-09-10", 80.0).await;
    held.p.priced(&brook, "2024-09-10", 20.0).await;
    assert_eq!(held.cascade().await, (1_000, 100));
    assert_eq!(held.told(&held.account, &brook, None).await, (0, 0));
}

#[tokio::test]
async fn div_s10_the_oldest_shares_take_the_share_of_their_own_cost() {
    let held = Held::none_yet().await;
    held.p
        .services
        .account_service
        .change_cost_basis_method(&held.account, CostBasisMethod::Fifo)
        .await
        .expect("the method");
    held.bought("2024-01-10", 5, 100).await;
    held.bought("2024-02-10", 5, 200).await;
    held.p.priced(&held.cascade, "2024-02-10", 150.0).await;
    held.paid("2024-06-10", 150).await;
    assert_eq!(held.cascade().await, (1_000, 150));
    held.sold("2024-09-10", 5, 150).await;
    assert_eq!(held.cascade().await, (-1_500, 150));
}

#[tokio::test]
async fn div_s11_half_of_the_units_lost_leaves_the_total_return_as_it_was() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    held.p
        .services
        .account_service
        .record_write_off(
            &held.account,
            held.cascade.clone(),
            on("2024-09-10"),
            shares(5),
            WriteOffReason::Lost,
            None,
        )
        .await
        .expect("a write-off");
    assert_eq!(held.cascade().await, (1_000, 100));
    let page = held.page(&held.account, None).await;
    assert_eq!(page.total_realized_pnl, -500 * EURO);
}

#[tokio::test]
async fn div_s12_a_part_of_the_money_paid_back_keeps_every_dividend_counted() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    held.p
        .services
        .account_service
        .record_return_of_capital(
            &held.account,
            held.cascade.clone(),
            PaymentTerms::new(on("2024-09-10"), 200 * EURO, PaidIn::new("EUR", EURO), None),
        )
        .await
        .expect("a return of capital");
    held.p.priced(&held.cascade, "2024-09-10", 80.0).await;
    assert_eq!(held.cascade().await, (1_250, 100));
}

// DIV-074, last clause — shares that cost nothing give up the dividends with the units.
#[tokio::test]
async fn div_074_shares_that_cost_nothing_take_the_share_of_their_units() {
    let held = Held::none_yet().await;
    held.bought("2024-01-10", 10, 0).await;
    held.paid("2024-06-10", 100).await;
    held.sold("2024-09-10", 5, 100).await;
    held.bought("2024-10-10", 5, 100).await;
    // 10 shares worth 1 000.00 that cost 500.00, with 50.00 of the dividends.
    assert_eq!(held.cascade().await, (11_000, 100));
}

#[tokio::test]
async fn div_077_a_fee_in_units_and_a_split_keep_every_dividend_counted() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    held.fee("2024-09-10", 5).await;
    held.p.priced(&held.cascade, "2024-09-10", 200.0).await;
    assert_eq!(held.cascade().await, (1_000, 100));
    held.p
        .splits()
        .record_split(
            &held.account,
            held.cascade.clone(),
            on("2024-10-10"),
            2 * EURO,
            None,
        )
        .await
        .expect("a split");
    held.p.priced(&held.cascade, "2024-10-10", 100.0).await;
    assert_eq!(held.cascade().await, (1_000, 100));
}

#[tokio::test]
async fn div_075_a_fee_that_leaves_nothing_leaves_no_dividend_counted() {
    let held = Held::ten_shares_that_paid_a_hundred().await;
    held.fee("2024-09-10", 0).await;
    held.bought("2026-03-10", 10, 100).await;
    // A fee leaves the cost (FEE-023): 1 000.00 of value for 2 000.00 of cost, no dividend.
    assert_eq!(held.cascade().await, (-5_000, 100));
}

// FXR-033 — worth 200.00 $ a share at 0.50 €, its cost; the 200.00 $ paid were 100.00 € on
// their day, and no rate touches them again.
#[tokio::test]
async fn fxr_033_the_dividends_of_an_asset_in_dollars_count_in_the_account_s_currency() {
    let held = Held::none_yet().await;
    let rates = &held.p.services.currency_service;
    rates
        .record_currency_rate("USD".into(), "EUR".into(), day("2024-01-01"), EURO / 2)
        .await
        .expect("a rate");
    let globex = held.p.stock("Globex", "USD").await;
    held.p.priced(&globex, "2024-01-01", 200.0).await;
    let opened = held.p.opened(&held.account, &globex, "2024-01-10", 10, 100);
    opened.await;
    let accounts = &held.p.services.account_service;
    let terms = PaymentTerms::new(
        on("2024-06-10"),
        200 * EURO,
        PaidIn::new("USD", EURO / 2),
        None,
    );
    accounts
        .record_dividend(&held.account, globex.clone(), terms)
        .await
        .expect("a dividend");
    let lost = WriteOffReason::Lost;
    accounts
        .record_write_off(
            &held.account,
            globex.clone(),
            on("2024-09-10"),
            shares(5),
            lost,
            None,
        )
        .await
        .expect("a write-off");
    assert_eq!(held.told(&held.account, &globex, None).await, (1_000, 100));
}
