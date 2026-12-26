use super::*;
use crate::agent_connection::requests::ShownValue;
use crate::context::account::{EntryDate, PaidIn, PaymentTerms, TransactionType};
use crate::context::asset::{Asset, AssetCategory, AssetClass, AssetKind};
use crate::shared::domain::iso_date::day;

const M: i64 = 1_000_000;

/// 45.00 in `currency`, at `rate`, received from Harbor Partners, in dollars, by an account in
/// euros.
fn received(kind: TransactionType, currency: &str, rate: i64) -> TypedTransaction {
    let (account_id, asset_id) = ("acc-1".to_string(), "asset-harbor".to_string());
    let date = EntryDate::on_the_day(day("2026-06-02"));
    let terms = PaymentTerms::new(date, 45 * M, PaidIn::new(currency, rate), None);
    let transaction = if kind == TransactionType::Dividend {
        Transaction::dividend(account_id, asset_id, terms)
    } else {
        Transaction::return_of_capital(account_id, asset_id, terms)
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

// AGT-081 (DIV-030, ROC-010) — an amount received is shown with the currency it was recorded
// in, a rate of 1 changing nothing to it. Nothing else has one.
#[test]
fn agt_081_an_amount_received_is_shown_with_its_currency() {
    for kind in RECEIVED {
        for (rate, currency) in [(920_000, "USD"), (M, "USD"), (M, "EUR")] {
            let typed = received(kind, currency, rate);
            let shown = shown(&typed, &typed.transaction);
            assert_eq!(shown.quantity, "45");
            assert_eq!(shown.received_currency.as_deref(), Some(currency));
            assert_eq!(shown.currency, "EUR");
        }
    }
    let mut purchase = received(TransactionType::Dividend, "USD", 920_000);
    purchase.transaction.transaction_type = TransactionType::Purchase;
    let shown_purchase = shown(&purchase, &purchase.transaction);
    assert_eq!(shown_purchase.received_currency, None);
}

// AGT-081 (DIV-030, ROC-010) — an amount received keeps the currency it was recorded in when
// its asset's is edited afterwards.
#[test]
fn agt_081_an_amount_received_is_shown_in_the_currency_it_was_recorded_in() {
    for kind in RECEIVED {
        let mut typed = received(kind, "USD", 920_000);
        if let Some(asset) = typed.asset.as_mut() {
            asset.currency = "CAD".to_string();
        }
        let shown = shown(&typed, &typed.transaction);
        assert_eq!(shown.received_currency.as_deref(), Some("USD"));
    }
}

// AGT-088 — 45.00 dollars at a rate of 1 becoming 45.00 euros moves the currency, and nothing
// else.
#[test]
fn agt_088_an_amount_whose_currency_changes_moves_its_currency_alone() {
    for kind in RECEIVED {
        let (abroad, converted) = (received(kind, "USD", M), received(kind, "EUR", M));
        let was = shown(&abroad, &abroad.transaction);
        let becomes = shown(&converted, &converted.transaction);
        assert_eq!(was.moved_to(&becomes), [ShownValue::Currency]);
    }
}
