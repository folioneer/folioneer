use super::*;

// AST-023 — None ISIN is always valid (the field is optional).
#[test]
fn new_accepts_no_isin() {
    let asset = Asset::new(
        AssetKind::Custom,
        "Apple".into(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".into(),
        3,
        "AAPL".into(),
        None,
        None,
        false,
    )
    .unwrap();
    assert!(asset.isin.is_none());
}

// AST-023 + WEB-016 — well-formed ISIN passes validation and is stored
// in the normalized uppercase form (trimmed + uppercased).
#[test]
fn new_accepts_and_normalizes_valid_isin() {
    let asset = Asset::new(
        AssetKind::Listed,
        "iShares S&P 500".into(),
        AssetClass::ETF,
        AssetCategory::default(),
        "USD".into(),
        3,
        "CSPX".into(),
        Some("  ie00b53l3w79  ".into()),
        None,
        false,
    )
    .unwrap();
    assert_eq!(asset.isin.as_deref(), Some("IE00B53L3W79"));
}

// AST-023 — malformed ISIN (here: 11 chars) is rejected with
// InvalidIsinFormat. Sub-variants of IsinFormatError collapse to the
// single domain code per `isin.rs` doc.
#[test]
fn new_rejects_malformed_isin() {
    let err = Asset::new(
        AssetKind::Custom,
        "Apple".into(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".into(),
        3,
        "AAPL".into(),
        Some("IE00B53L3W7".into()),
        None,
        false,
    )
    .unwrap_err();
    assert!(matches!(err, AssetError::InvalidIsinFormat));
}

// AST-023 — ISIN with a bad Luhn check digit also collapses to
// InvalidIsinFormat (no sub-variant exposure on the wire).
#[test]
fn new_rejects_isin_with_bad_check_digit() {
    let err = Asset::new(
        AssetKind::Custom,
        "Apple".into(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".into(),
        3,
        "AAPL".into(),
        Some("IE00B53L3W70".into()),
        None,
        false,
    )
    .unwrap_err();
    assert!(matches!(err, AssetError::InvalidIsinFormat));
}

// AST-023 — update_from can set ISIN when previously None and clear it
// when None is passed.
#[test]
fn update_from_can_set_and_clear_isin() {
    let base = Asset::new(
        AssetKind::Custom,
        "Apple".into(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "USD".into(),
        3,
        "AAPL".into(),
        None,
        None,
        false,
    )
    .unwrap();
    // Set
    let with_isin = base
        .clone()
        .update_from(AssetEdit {
            kind: AssetKind::Listed,
            name: "Apple".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: Some("US0378331005".into()),
            exchange: None,
            interest_bearing: false,
        })
        .unwrap();
    assert_eq!(with_isin.isin.as_deref(), Some("US0378331005"));
    // Clear
    let cleared = with_isin
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Apple".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap();
    assert!(cleared.isin.is_none());
}
