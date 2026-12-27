//! The portfolio's unrealized gain counts what the exchange rates brought: each cost follows
//! the account's in the reference currency, at the rate of the date it was paid (ACC-027A to
//! ACC-027F, ACC-S10 to ACC-S18).

mod common;
#[path = "common/day.rs"]
mod day;
#[path = "common/portfolio.rs"]
mod portfolio;

use day::day;
use folioneer_lib::use_cases::transaction::trade::TradeFigures;

use folioneer_lib::context::account::EntryDate;
use std::sync::Arc;

use common::micro;
use folioneer_lib::context::account::CostBasisMethod;
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::portfolio::account_summary::AccountSummaryUseCase;
use folioneer_lib::use_cases::portfolio::profile_overview::ProfileOverviewUseCase;
use folioneer_lib::use_cases::portfolio::shared::account_summaries::AccountSummaries;
use folioneer_lib::use_cases::transaction::cash::CashUseCase;
use folioneer_lib::use_cases::transaction::share_exchange::{
    ShareExchangeRequest, ShareExchangeUseCase,
};
use folioneer_lib::use_cases::transaction::transfer::{TransferFigures, TransferUseCase};
use jiff::civil::Date;
use portfolio::Portfolio;

const FIRST: &str = "2024-02-05";
const SECOND: &str = "2024-06-03";
const THIRD: &str = "2024-09-02";
const LATELY: &str = "2025-03-03";

fn date(text: &str) -> Date {
    text.parse().expect("a date written YYYY-MM-DD")
}

/// A portfolio in euros.
struct Euros(Portfolio);

impl Euros {
    /// With what a dollar was worth from each of these days.
    async fn dollar(rates: &[(&str, i64)]) -> Self {
        let p = Portfolio::new().await;
        for (since, cents) in rates {
            p.services
                .currency_service
                .record_currency_rate("USD".into(), "EUR".into(), day(since), cents * 10_000)
                .await
                .expect("rate");
        }
        Self(p)
    }

    async fn deposited(&self, account: &str, day: &str, amount: i64) {
        CashUseCase::new(
            Arc::clone(&self.0.services.account_service),
            Arc::clone(&self.0.services.asset_service) as _,
        )
        .record_deposit(
            account,
            EntryDate::on_the_day(date(day)),
            micro(amount),
            None,
        )
        .await
        .expect("deposit");
    }

    /// Bought in the account's own currency, with the cash it takes.
    async fn bought(&self, account: &str, asset: &str, day: &str, units: i64, price: i64) {
        self.deposited(account, day, units * price).await;
        self.0
            .trade()
            .buy_holding(
                account,
                TradeFigures {
                    asset_id: asset.into(),
                    date: EntryDate::on_the_day(date(day)),
                    quantity: from_surface(micro(units)),
                    unit_price: micro(price),
                    exchange_rate: Some(micro(1)),
                    fees: 0,
                    total_amount: None,
                    note: None,
                },
            )
            .await
            .expect("purchase");
    }

    async fn transferred(&self, from: &str, to: &str, asset: &str, rate: Option<i64>) {
        TransferUseCase::new(
            Arc::clone(&self.0.services.account_service),
            Arc::clone(&self.0.services.asset_service) as _,
            Arc::clone(&self.0.services.currency_service),
        )
        .record_transfer(
            from,
            to,
            asset.into(),
            TransferFigures {
                date: EntryDate::on_the_day(date(SECOND)),
                quantity_sent: from_surface(micro(10)),
                quantity_received: from_surface(micro(10)),
                exchange_rate: rate,
                note: None,
            },
        )
        .await
        .expect("transfer");
    }

    /// Ten shares of `given` against ten of `received`, each worth `value`, and cash.
    async fn exchanged(&self, account: &str, given: &str, received: &str, value: i64, cash: i64) {
        ShareExchangeUseCase::new(
            Arc::clone(&self.0.services.account_service),
            Arc::clone(&self.0.services.asset_service) as _,
            Arc::clone(&self.0.services.currency_service),
        )
        .record_share_exchange(
            account,
            ShareExchangeRequest {
                asset_given_id: given.into(),
                asset_received_id: received.into(),
                date: EntryDate::on_the_day(date(SECOND)),
                quantity_given: from_surface(micro(10)),
                quantity_received: from_surface(micro(10)),
                cash_paid: Some(micro(cash)),
                cash_rate: None,
                value_received: Some(micro(value)),
                value_rate: None,
                note: None,
                spin_off: false,
                spin_off_percentage: None,
                fraction: None,
            },
        )
        .await
        .expect("exchange");
    }

    async fn fifo(&self, account: &str) {
        self.0
            .services
            .account_service
            .change_cost_basis_method(account, CostBasisMethod::Fifo)
            .await
            .expect("FIFO");
    }

    async fn read(&self) -> AccountSummaries {
        AccountSummaryUseCase::new(
            Arc::clone(&self.0.services.account_service),
            Arc::clone(&self.0.services.asset_service) as _,
            Arc::clone(&self.0.services.currency_service),
        )
        .get_account_summaries()
        .await
        .expect("summaries")
    }

    /// PFL-055 — whether the value of the only profile is said partial.
    async fn profile_value_is_partial(&self) -> bool {
        let overview = ProfileOverviewUseCase::new(
            Arc::clone(&self.0.services.profile_service),
            Arc::clone(&self.0.services.account_service),
            Arc::clone(&self.0.services.asset_service) as _,
            Arc::clone(&self.0.services.currency_service),
        );
        let rows = overview.read().await.expect("profiles").rows;
        rows.iter().any(|row| row.value_incomplete)
    }

    /// The portfolio's unrealized gain, and whether its total is partial.
    async fn gain(&self) -> (Option<i64>, bool) {
        let total = self.read().await.total;
        (total.total_unrealized_pnl, total.incomplete)
    }

    async fn own_gain(&self, account: &str) -> Option<i64> {
        let rows = self.read().await.summaries;
        let row = rows.into_iter().find(|row| row.id == account);
        row.expect("the account").total_unrealized_pnl
    }
}

#[tokio::test]
async fn acc_s10_the_dollar_rose_the_shares_did_not_move() {
    let p = Euros::dollar(&[(FIRST, 80), (LATELY, 90)]).await;
    let (pea, broker) = (
        p.0.account("PEA", "EUR").await,
        p.0.account("Broker", "USD").await,
    );
    let (ardent, boreal) = (p.0.stock("ARD", "EUR").await, p.0.stock("BOR", "USD").await);
    p.bought(&pea, &ardent, FIRST, 10, 100).await;
    p.0.priced(&ardent, LATELY, 105.0).await;
    p.bought(&broker, &boreal, FIRST, 10, 100).await;
    p.0.priced(&boreal, LATELY, 100.0).await;
    assert_eq!(p.own_gain(&pea).await, Some(micro(50)));
    assert_eq!(p.own_gain(&broker).await, Some(0));
    assert_eq!(p.gain().await, (Some(micro(150)), false));
}

/// Ten shares at 100 with a dollar at 0.80, ten more at 0.90, then ten sold.
async fn two_purchases_then_a_sale(fifo: bool) -> (Option<i64>, bool) {
    let p = Euros::dollar(&[(FIRST, 80), (SECOND, 90)]).await;
    let broker = p.0.account("Broker", "USD").await;
    if fifo {
        p.fifo(&broker).await;
    }
    let ardent = p.0.stock("ARD", "USD").await;
    p.bought(&broker, &ardent, FIRST, 10, 100).await;
    p.bought(&broker, &ardent, SECOND, 10, 100).await;
    p.0.sold(&broker, &ardent, THIRD, 10, 100).await;
    p.0.priced(&ardent, LATELY, 100.0).await;
    p.gain().await
}

#[tokio::test]
async fn acc_s11_two_purchases_then_a_sale_at_the_average_cost() {
    let gain = two_purchases_then_a_sale(false).await;
    assert_eq!(gain, (Some(micro(50)), false));
}

#[tokio::test]
async fn acc_s12_two_purchases_then_a_sale_the_oldest_shares_first() {
    let gain = two_purchases_then_a_sale(true).await;
    assert_eq!(gain, (Some(0), false));
}

#[tokio::test]
async fn acc_s13_a_purchase_older_than_the_rates() {
    let p = Euros::dollar(&[(LATELY, 90)]).await;
    let broker = p.0.account("Broker", "USD").await;
    let ardent = p.0.stock("ARD", "USD").await;
    p.bought(&broker, &ardent, FIRST, 10, 100).await;
    p.0.priced(&ardent, LATELY, 120.0).await;
    assert_eq!(p.gain().await, (Some(micro(180)), true));
    assert!(!p.profile_value_is_partial().await);

    // ACC-027F — nothing of that cost counts any more: the total is whole.
    p.0.sold(&broker, &ardent, LATELY, 10, 120).await;
    assert_eq!(p.gain().await, (None, false));
}

/// Shares bought at 0.80 and moved at 0.85, in accounts in dollars.
async fn moved_to_the_bank() -> (Euros, String) {
    let p = Euros::dollar(&[(FIRST, 80), (SECOND, 85), (LATELY, 90)]).await;
    let old = p.0.account("Old Broker", "USD").await;
    let bank = p.0.account("Bank", "USD").await;
    let ardent = p.0.stock("ARD", "USD").await;
    p.bought(&old, &ardent, FIRST, 10, 100).await;
    p.transferred(&old, &bank, &ardent, None).await;
    p.0.priced(&ardent, LATELY, 100.0).await;
    (p, old)
}

#[tokio::test]
async fn acc_s14_shares_moved_to_another_account_in_dollars() {
    let (p, _) = moved_to_the_bank().await;
    assert_eq!(p.gain().await, (Some(micro(100)), false));
}

#[tokio::test]
async fn acc_s15_the_account_the_shares_came_from_is_deleted() {
    let (p, old) = moved_to_the_bank().await;
    let services = &p.0.services;
    let mut unit = services.transactions.begin().await.expect("a write");
    let deleted = services.account_service.delete_in(&mut unit, &old).await;
    deleted.expect("the account deleted");
    unit.commit().await.expect("written");
    assert_eq!(p.gain().await, (Some(micro(50)), false));
}

#[tokio::test]
async fn acc_s16_shares_moved_to_an_account_in_euros() {
    let p = Euros::dollar(&[(FIRST, 80), (SECOND, 85), (LATELY, 90)]).await;
    let broker = p.0.account("Broker", "USD").await;
    let bank = p.0.account("Bank", "EUR").await;
    let ardent = p.0.stock("ARD", "USD").await;
    p.bought(&broker, &ardent, FIRST, 10, 100).await;
    p.transferred(&broker, &bank, &ardent, None).await;
    p.0.priced(&ardent, LATELY, 100.0).await;
    assert_eq!(p.own_gain(&bank).await, Some(micro(50)));
    assert_eq!(p.gain().await, (Some(micro(50)), false));
}

/// ACC-027D — from an account in the reference currency, the cost given up is the one it had.
#[tokio::test]
async fn acc_027d_shares_moved_out_of_an_account_in_euros() {
    let p = Euros::dollar(&[(FIRST, 80), (SECOND, 85), (LATELY, 90)]).await;
    let bank = p.0.account("Bank", "EUR").await;
    let broker = p.0.account("Broker", "USD").await;
    let ardent = p.0.stock("ARD", "EUR").await;
    p.bought(&bank, &ardent, FIRST, 10, 100).await;
    p.transferred(&bank, &broker, &ardent, Some(1_250_000))
        .await;
    p.0.priced(&ardent, LATELY, 100.0).await;
    let service = &p.0.services.currency_service;
    let rate = service.record_currency_rate("EUR".into(), "USD".into(), day(LATELY), 1_200_000);
    rate.await.expect("rate");
    // 10 × 100 € × 1.20 = 1 200 USD, at 0.90 € a dollar: 1 080 €, for the 1 000 € paid.
    assert_eq!(p.gain().await, (Some(micro(80)), false));
}

/// ACC-027D — a merger that gives cash too: the rest of the cost, whatever the method.
#[tokio::test]
async fn acc_s17_shares_exchanged_in_a_merger_partly_for_cash() {
    for fifo in [false, true] {
        let p = Euros::dollar(&[(FIRST, 80), (LATELY, 90)]).await;
        let broker = p.0.account("Broker", "USD").await;
        if fifo {
            p.fifo(&broker).await;
        }
        let (ardent, boreal) = (p.0.stock("ARD", "USD").await, p.0.stock("BOR", "USD").await);
        p.bought(&broker, &ardent, FIRST, 10, 100).await;
        p.exchanged(&broker, &ardent, &boreal, 75, 250).await;
        p.0.priced(&boreal, LATELY, 75.0).await;
        assert_eq!(p.gain().await, (Some(micro(75)), false), "fifo: {fifo}");
    }
}

#[tokio::test]
async fn acc_s18_dollars_kept_in_cash() {
    let p = Euros::dollar(&[(FIRST, 80), (LATELY, 90)]).await;
    let broker = p.0.account("Broker", "USD").await;
    p.deposited(&broker, FIRST, 1000).await;
    assert_eq!(p.read().await.total.total_global_value, micro(900));
    assert_eq!(p.gain().await, (None, false));
}
