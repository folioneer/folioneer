//! A purchase, a sale and a dividend between two currencies need their exchange rate, which is
//! one in the account's currency (TRX-014, TRX-015).

#[path = "common/portfolio.rs"]
mod portfolio;

use folioneer_lib::context::account::AmountPaid;
use folioneer_lib::context::account::EntryDate;
use folioneer_lib::context::account::TradeOp;
use folioneer_lib::context::account::{AccountError, Transaction};
use folioneer_lib::shared::domain::quantity::from_surface;
use folioneer_lib::use_cases::transaction::correction::CorrectionFields;
use folioneer_lib::use_cases::transaction::income::IncomeUseCase;
use folioneer_lib::use_cases::transaction::shared::{code_of, ensure_cash_asset};
use folioneer_lib::use_cases::transaction::trade::TradeFigures;
use portfolio::Portfolio;
use std::sync::Arc;

const EURO: i64 = 1_000_000;
const DAY: &str = "2026-03-02";

fn day() -> jiff::civil::Date {
    DAY.parse().expect("a date")
}

// TRX-014 — without a rate nothing is recorded, and what the account holds is not judged first:
// it holds none of the asset.
#[tokio::test]
async fn trx_014_a_missing_rate_is_refused_before_what_the_account_holds() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let ardent = p.stock("ARDENT", "USD").await;
    let services = &p.services;
    let income = IncomeUseCase::new(
        Arc::clone(&services.account_service),
        Arc::clone(&services.asset_service) as _,
    );
    let trade = p.trade();
    let one = from_surface(EURO);

    let sold = trade.sell_holding(
        &account,
        TradeFigures {
            asset_id: ardent.clone(),
            date: EntryDate::on_the_day(day()),
            quantity: one,
            unit_price: EURO,
            exchange_rate: None,
            fees: 0,
            total_amount: None,
            note: None,
        },
    );
    let sold = sold.await.expect_err("sale");
    assert_eq!(code_of(&sold), "ExchangeRateMissing");
    let bought = trade.buy_holding(
        &account,
        TradeFigures {
            asset_id: ardent.clone(),
            date: EntryDate::on_the_day(day()),
            quantity: one,
            unit_price: EURO,
            exchange_rate: None,
            fees: 0,
            total_amount: None,
            note: None,
        },
    );
    let bought = bought.await.expect_err("purchase");
    assert_eq!(code_of(&bought), "ExchangeRateMissing");
    let paid = income.record_dividend(
        &account,
        ardent,
        EntryDate::on_the_day(day()),
        AmountPaid::new(EURO, Some("USD".to_string()), None),
        None,
    );
    let paid = paid.await.expect_err("dividend");
    assert_eq!(code_of(&paid), "ExchangeRateMissing");

    let all = services
        .account_service
        .get_all_transactions_for_account(&account)
        .await
        .expect("transactions");
    assert!(all.is_empty());
}

// TRX-014 / TRX-015 — a purchase recorded in the account's currency at another rate than one
// keeps it when its correction gives none or the same; a new one is refused.
#[tokio::test]
async fn trx_014_a_corrected_purchase_keeps_the_rate_recorded() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let local = p.stock("LOCAL", "EUR").await;
    let accounts = &p.services.account_service;
    ensure_cash_asset(&*p.services.asset_service, "EUR")
        .await
        .expect("the cash line");
    accounts
        .record_deposit(&account, EntryDate::on_the_day(day()), 1_000 * EURO, None)
        .await
        .expect("deposit");
    let ten = from_surface(10 * EURO);
    let bought = accounts
        .buy_holding(
            &account,
            TradeOp {
                asset_id: local,
                date: EntryDate::on_the_day(day()),
                quantity: ten,
                unit_price: 50 * EURO,
                exchange_rate: 900_000,
                fees: 0,
                total_amount: None,
                note: None,
            },
        )
        .await
        .expect("bought before the rule");

    let corrected = |rate: Option<i64>| {
        let (recording, bought, account) = (p.recording(), &bought, &account);
        async move {
            let corrected: Result<Transaction, AccountError> = recording
                .correct_transaction(
                    account,
                    &bought.id,
                    CorrectionFields {
                        date: EntryDate::on_the_day(bought.date),
                        quantity: from_surface(4 * EURO),
                        unit_price: 50 * EURO,
                        currency: None,
                        exchange_rate: rate,
                        fees: 0,
                        total: None,
                        note: None,
                    },
                )
                .await;
            corrected
        }
    };
    for kept in [None, Some(900_000)] {
        let corrected = corrected(kept).await.expect("corrected");
        assert_eq!(corrected.exchange_rate, 900_000);
        assert_eq!(corrected.total_amount, 180 * EURO);
    }
    let refused = corrected(Some(800_000)).await.expect_err("another rate");
    assert_eq!(code_of(&refused), "ExchangeRateNotOne");
    let put_right = corrected(Some(EURO)).await.expect("a rate of one");
    assert_eq!(put_right.total_amount, 200 * EURO);
}

// TRX-062 / TRX-015 — in the account's currency recording refuses a rate as the draft does: one
// not positive, then another than one.
#[tokio::test]
async fn trx_015_recording_refuses_a_rate_as_the_draft_does() {
    let p = Portfolio::new().await;
    let account = p.account("Broker", "EUR").await;
    let local = p.stock("LOCAL", "EUR").await;
    let trade = p.trade();
    for (rate, refusal) in [
        (0, "ExchangeRateNotPositive"),
        (900_000, "ExchangeRateNotOne"),
    ] {
        let one = from_surface(EURO);
        let bought = trade.buy_holding(
            &account,
            TradeFigures {
                asset_id: local.clone(),
                date: EntryDate::on_the_day(day()),
                quantity: one,
                unit_price: EURO,
                exchange_rate: Some(rate),
                fees: 0,
                total_amount: None,
                note: None,
            },
        );
        let refused = bought.await.expect_err("refused");
        assert_eq!(code_of(&refused), refusal);
    }
}
