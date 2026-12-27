use super::super::exchange::Exchange;
use super::*;

/// Constructs a canonical exchange value for use in tests.
fn xpar() -> Exchange {
    super::super::exchange::lookup("XPAR").expect("XPAR must be in the curated set")
}

/// Constructs a non-canonical exchange value for use in tests (AST-001 rejection path).
fn bogus_exchange() -> Exchange {
    Exchange {
        code: "BOGUS".to_string(),
        label: "Bogus Exchange".to_string(),
    }
}

fn equity_with_exchange(id: &str, exchange: Option<Exchange>) -> Asset {
    Asset::restore(
        id.to_string(),
        AssetKind::Custom,
        "Apple".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".to_string(),
        3,
        "AAPL".to_string(),
        None,
        false,
        exchange,
        false,
        false,
    )
}

// Asset::restore round-trips exchange = None
#[test]
fn restore_accepts_exchange_none() {
    let asset = equity_with_exchange("a1", None);
    assert!(asset.exchange.is_none());
}

// Asset::restore round-trips exchange = Some(canonical)
#[test]
fn restore_accepts_canonical_exchange() {
    let asset = equity_with_exchange("a1", Some(xpar()));
    let exchange = asset.exchange.expect("exchange should be Some");
    assert_eq!(exchange.code, "XPAR");
}

// Asset::new accepts exchange = None (AST-001 — absent is always valid)
#[test]
fn new_accepts_no_exchange() {
    let result = Asset::new(
        AssetKind::Custom,
        "Apple".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".to_string(),
        3,
        "AAPL".to_string(),
        None,
        None,
        false,
    );
    let asset = result.unwrap();
    assert!(asset.exchange.is_none());
}

// Asset::new accepts exchange = Some(canonical) (AST-001 — curated membership passes)
#[test]
fn new_accepts_canonical_exchange() {
    let result = Asset::new(
        AssetKind::Listed,
        "Air Liquide".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "EUR".to_string(),
        4,
        "AI".to_string(),
        Some("US0378331005".to_string()),
        Some(xpar()),
        false,
    );
    assert!(result.is_ok());
    let asset = result.unwrap();
    let exchange = asset.exchange.expect("exchange should be Some");
    assert_eq!(exchange.code, "XPAR");
}

// Asset::new rejects exchange = Some(non-curated) with InvalidExchange (AST-001)
#[test]
fn new_rejects_non_curated_exchange() {
    let err = Asset::new(
        AssetKind::Custom,
        "Some Asset".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".to_string(),
        3,
        "REF".to_string(),
        None,
        Some(bogus_exchange()),
        false,
    )
    .unwrap_err();
    assert!(
        matches!(&err, AssetError::InvalidExchange { exchange_code } if exchange_code == "BOGUS"),
        "expected InvalidExchange {{ code: \"BOGUS\" }}, got: {err:?}"
    );
}

// update_from accepts exchange = None → no exchange after update (AST-022 clear)
#[test]
fn update_from_clears_exchange_when_none_passed() {
    let asset = equity_with_exchange("a1", Some(xpar()));
    let updated = asset
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Apple".to_string(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".to_string(),
            risk_level: 3,
            reference: "AAPL".to_string(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap();
    assert!(updated.exchange.is_none());
}

// update_from accepts exchange = Some(canonical) when currently None (AST-022 set)
#[test]
fn update_from_sets_exchange_when_previously_none() {
    let asset = equity_with_exchange("a1", None);
    let updated = asset
        .update_from(AssetEdit {
            kind: AssetKind::Listed,
            name: "Air Liquide".to_string(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "EUR".to_string(),
            risk_level: 4,
            reference: "AI".to_string(),
            isin: Some("US0378331005".to_string()),
            exchange: Some(xpar()),
            interest_bearing: false,
        })
        .unwrap();
    let exchange = updated
        .exchange
        .expect("exchange should be Some after update");
    assert_eq!(exchange.code, "XPAR");
}

// update_from changes exchange from one canonical value to another (AST-022 change)
#[test]
fn update_from_changes_exchange_to_different_canonical_value() {
    let initial = super::super::exchange::lookup("XNAS").expect("XNAS must be in the curated set");
    let asset = equity_with_exchange("a1", Some(initial));
    let updated = asset
        .update_from(AssetEdit {
            kind: AssetKind::Listed,
            name: "Air Liquide".to_string(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "EUR".to_string(),
            risk_level: 4,
            reference: "AI".to_string(),
            isin: Some("US0378331005".to_string()),
            exchange: Some(xpar()),
            interest_bearing: false,
        })
        .unwrap();
    let exchange = updated
        .exchange
        .expect("exchange should be Some after update");
    assert_eq!(exchange.code, "XPAR");
}

// update_from rejects non-curated exchange with InvalidExchange (AST-001)
#[test]
fn update_from_rejects_non_curated_exchange() {
    let asset = equity_with_exchange("a1", None);
    let err = asset
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Some Asset".to_string(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".to_string(),
            risk_level: 3,
            reference: "REF".to_string(),
            isin: None,
            exchange: Some(bogus_exchange()),
            interest_bearing: false,
        })
        .unwrap_err();
    assert!(
        matches!(&err, AssetError::InvalidExchange { exchange_code } if exchange_code == "BOGUS"),
        "expected InvalidExchange {{ code: \"BOGUS\" }}, got: {err:?}"
    );
}
