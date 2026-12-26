use super::*;
use crate::agent_connection::requests::ShownValue;
use crate::context::account::{EntryDate, ReturnOfCapitalTerms, TransactionType};
use crate::context::asset::{Asset, AssetCategory, AssetClass, AssetKind};
use crate::shared::domain::iso_date::day;

const M: i64 = 1_000_000;

/// 45.00 received from Harbor Partners, in dollars, by an account in euros, at `rate`.
fn received(kind: TransactionType, rate: i64) -> TypedTransaction {
    let (account_id, asset_id) = ("acc-1".to_string(), "asset-harbor".to_string());
    let date = EntryDate::on_the_day(day("2026-06-02"));
    let transaction = if kind == TransactionType::Dividend {
        Transaction::new_dividend(account_id, asset_id, date, 45 * M, rate, None)
    } else {
        let currency = if rate == M { "EUR" } else { "USD" };
        let terms = ReturnOfCapitalTerms::new(date, 45 * M, rate, None);
        Transaction::return_of_capital(account_id, asset_id, currency.to_string(), terms)
    }
    .expect("an amount received");
    let asset = Asset::new(
        AssetKind::Listed,
        "Harbor Partners".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".to_string(),
        3,
        "HBP".to_string(),
        Some("US0000000002".to_string()),
        None,
        false,
    )
    .expect("an asset");
    TypedTransaction {
        transaction,
        account_name: "Brokerage".to_string(),
        currency: "EUR".to_string(),
        asset: Some(asset),
    }
}

const RECEIVED: [TransactionType; 2] =
    [TransactionType::Dividend, TransactionType::ReturnOfCapital];

// AGT-081 (DIV-029, ROC-010) — an amount received is shown with the currency it is in: the
// asset's, or the account's at a rate of exactly 1. Nothing else has one.
#[test]
fn agt_081_an_amount_received_is_shown_with_its_currency() {
    for kind in RECEIVED {
        for (rate, currency) in [(920_000, "USD"), (M, "EUR")] {
            let typed = received(kind, rate);
            let shown = shown(&typed, &typed.transaction);
            assert_eq!(shown.quantity, "45");
            assert_eq!(shown.received_currency.as_deref(), Some(currency));
            assert_eq!(shown.currency, "EUR");
        }
    }
    let mut purchase = received(TransactionType::Dividend, 920_000);
    purchase.transaction.transaction_type = TransactionType::Purchase;
    let shown_purchase = shown(&purchase, &purchase.transaction);
    assert_eq!(shown_purchase.received_currency, None);
}

// AGT-081 (ROC-010) — a return of capital keeps the currency it was recorded in when its
// asset's is edited afterwards.
#[test]
fn agt_081_a_return_of_capital_is_shown_in_the_currency_it_was_recorded_in() {
    let mut typed = received(TransactionType::ReturnOfCapital, 920_000);
    if let Some(asset) = typed.asset.as_mut() {
        asset.currency = "CAD".to_string();
    }
    let shown = shown(&typed, &typed.transaction);
    assert_eq!(shown.received_currency.as_deref(), Some("USD"));
}

// AGT-088 — 45.00 dollars becoming 45.00 euros is an amount received that moves.
#[test]
fn agt_088_an_amount_whose_currency_changes_moves() {
    for kind in RECEIVED {
        let (abroad, converted) = (received(kind, 920_000), received(kind, M));
        let was = shown(&abroad, &abroad.transaction);
        let becomes = shown(&converted, &converted.transaction);
        assert!(was.moved_to(&becomes).contains(&ShownValue::Quantity));
    }
}
