use super::*;
use crate::context::asset::domain::asset_kind::AssetCreationDefaults;

// The risk levels offered are exactly those an asset accepts, and every class's default
// is one of them.
#[test]
fn creation_defaults_offer_the_risk_levels_an_asset_accepts() {
    let defaults = AssetCreationDefaults::current();
    let accepts = |risk_level: u8| Asset::validate("Name", risk_level, "EUR", "REF", None);

    assert_eq!(defaults.risk_levels, vec![1, 2, 3, 4, 5]);
    assert!(defaults
        .risk_levels
        .iter()
        .all(|level| accepts(*level).is_ok()));
    assert!(matches!(
        accepts(0),
        Err(AssetError::InvalidRiskLevel { received: 0 })
    ));
    assert!(matches!(
        accepts(6),
        Err(AssetError::InvalidRiskLevel { received: 6 })
    ));
    assert!(defaults
        .classes
        .iter()
        .all(|entry| defaults.risk_levels.contains(&entry.default_risk)));
}

// CSH-015 / R3 — what a new asset starts from: every class but Cash, each with its
// default risk level, the preselected class among them, and the system category.
#[test]
fn creation_defaults_offer_every_class_but_cash_with_its_risk() {
    let defaults = AssetCreationDefaults::current();

    assert!(defaults
        .classes
        .iter()
        .all(|entry| entry.class != AssetClass::Cash));
    assert_eq!(defaults.classes.len(), 8);
    assert!(defaults
        .classes
        .iter()
        .all(|entry| entry.default_risk == entry.class.default_risk()));
    assert!(defaults
        .classes
        .iter()
        .any(|entry| entry.class == defaults.class && entry.default_risk == defaults.risk_level));
    assert_eq!(
        defaults.category_id,
        crate::context::asset::SYSTEM_CATEGORY_ID
    );
}

fn equity(id: &str, archived: bool) -> Asset {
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
        archived,
        None,
        false,
        false,
    )
}

fn cash() -> Asset {
    Asset::restore(
        "cash-usd".to_string(),
        AssetKind::Cash,
        "USD Cash".to_string(),
        AssetClass::Cash,
        AssetCategory::default(),
        "USD".to_string(),
        1,
        "USD".to_string(),
        None,
        false,
        None,
        false,
        false,
    )
}

// CSH-016 — system Cash Asset cannot be edited via update_from.
#[test]
fn update_from_rejects_system_cash_asset() {
    let err = cash()
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Renamed".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap_err();
    assert!(matches!(err, AssetError::CashAssetNotEditable));
}

// R6 — archived asset cannot be edited via update_from.
#[test]
fn update_from_rejects_archived_asset() {
    let err = equity("a1", true)
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Renamed".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived));
}

// update_from validates input after the state checks pass.
#[test]
fn update_from_rejects_empty_name() {
    let err = equity("a1", false)
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap_err();
    assert!(matches!(err, AssetError::NameEmpty));
}

// CSH-016 — system Cash Asset cannot be archived.
#[test]
fn archive_rejects_system_cash_asset() {
    assert!(matches!(
        cash().archive().unwrap_err(),
        AssetError::CashAssetNotEditable
    ));
}

// CSH-016 — system Cash Asset cannot be unarchived.
#[test]
fn unarchive_rejects_system_cash_asset() {
    assert!(matches!(
        cash().unarchive().unwrap_err(),
        AssetError::CashAssetNotEditable
    ));
}

// archive sets is_archived = true on a regular asset.
#[test]
fn archive_sets_archived_flag_on_user_asset() {
    let archived = equity("a1", false).archive().unwrap();
    assert!(archived.is_archived);
}

// unarchive clears is_archived on a regular asset.
#[test]
fn unarchive_clears_archived_flag_on_user_asset() {
    let unarchived = equity("a1", true).unarchive().unwrap();
    assert!(!unarchived.is_archived);
}

// MKT-150 — block_price_refresh sets the lock on a regular asset.
#[test]
fn block_price_refresh_sets_flag_on_user_asset() {
    let locked = equity("a1", false).block_price_refresh().unwrap();
    assert!(locked.price_refresh_blocked);
}

// MKT-156 — unblock_price_refresh clears the lock on a regular asset.
#[test]
fn unblock_price_refresh_clears_flag_on_user_asset() {
    let locked = equity("a1", false).block_price_refresh().unwrap();
    let unlocked = locked.unblock_price_refresh().unwrap();
    assert!(!unlocked.price_refresh_blocked);
}

// MKT-154 / CSH-016 — system Cash Asset cannot be locked.
#[test]
fn block_price_refresh_rejects_system_cash_asset() {
    assert!(matches!(
        cash().block_price_refresh().unwrap_err(),
        AssetError::CashAssetNotEditable
    ));
}

// MKT-154 / CSH-016 — system Cash Asset cannot be unlocked.
#[test]
fn unblock_price_refresh_rejects_system_cash_asset() {
    assert!(matches!(
        cash().unblock_price_refresh().unwrap_err(),
        AssetError::CashAssetNotEditable
    ));
}

// MKT-150 — block_price_refresh preserves all other fields (only the lock flips).
#[test]
fn block_price_refresh_preserves_other_fields() {
    let before = equity("a1", false);
    let after = before.clone().block_price_refresh().unwrap();
    assert_eq!(after.id, before.id);
    assert_eq!(after.name, before.name);
    assert_eq!(after.is_archived, before.is_archived);
    assert_eq!(after.reference, before.reference);
}

// MKT-155 — update_from preserves the price-refresh lock across an edit.
#[test]
fn update_from_preserves_price_refresh_lock() {
    let locked = equity("a1", false).block_price_refresh().unwrap();
    let updated = locked
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Renamed".into(),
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
    assert!(updated.price_refresh_blocked);
}

// ensure_user_managed rejects the system Cash Asset (used by delete service path).
#[test]
fn ensure_user_managed_rejects_system_cash_asset() {
    assert!(matches!(
        cash().ensure_user_managed().unwrap_err(),
        AssetError::CashAssetNotEditable
    ));
}

// update_from rewrites every mutable field while preserving id and is_archived.
#[test]
fn update_from_applies_all_field_changes() {
    let updated = equity("a1", false)
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Microsoft".into(),
            class: AssetClass::ETF,
            category: AssetCategory::from_storage("cat-tech".into(), "Tech".into()),
            currency: "EUR".into(),
            risk_level: 2,
            reference: "MSFT".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap();
    assert_eq!(updated.id, "a1");
    assert!(!updated.is_archived);
    assert_eq!(updated.name, "Microsoft");
    assert_eq!(updated.class, AssetClass::ETF);
    assert_eq!(updated.category.id, "cat-tech");
    assert_eq!(updated.currency, "EUR");
    assert_eq!(updated.risk_level, 2);
    assert_eq!(updated.reference, "MSFT");
}

// update_from normalizes reference: trims whitespace and uppercases.
#[test]
fn update_from_normalizes_reference() {
    let updated = equity("a1", false)
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "Apple".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "  msft  ".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap();
    assert_eq!(updated.reference, "MSFT");
}

// CSH-016 takes precedence over R6: a system Cash Asset that is also archived
// must surface CashAssetNotEditable, not Archived (cash check runs first).
#[test]
fn update_from_check_order_cash_before_archived() {
    let archived_cash = Asset::restore(
        "cash-usd".into(),
        AssetKind::Cash,
        "USD Cash".into(),
        AssetClass::Cash,
        AssetCategory::default(),
        "USD".into(),
        1,
        "USD".into(),
        None,
        true,
        None,
        false,
        false,
    );
    let err = archived_cash
        .update_from(AssetEdit {
            kind: AssetKind::Custom,
            name: "x".into(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".into(),
            risk_level: 3,
            reference: "AAPL".into(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        })
        .unwrap_err();
    assert!(matches!(err, AssetError::CashAssetNotEditable));
}

// AST-042 — an asset that has a transaction keeps its currency; one that has none changes it,
// and the currency it already has is no change.
#[test]
fn ast_042_an_asset_with_a_transaction_keeps_its_currency() {
    let ardent = equity("a1", false);
    assert_eq!(ardent.currency, "USD");

    let refused = ardent.ensure_keeps_currency("EUR", true);
    assert!(
        matches!(refused, Err(AssetError::CurrencyNotEditable)),
        "{refused:?}"
    );
    assert!(ardent.ensure_keeps_currency("USD", true).is_ok());
    assert!(ardent.ensure_keeps_currency("EUR", false).is_ok());
}

// AST-042 — the refusals of a Cash Asset (CSH-016) and of an archived asset (AST-006) come
// before the currency's.
#[test]
fn ast_042_a_cash_or_archived_asset_is_refused_before_its_currency() {
    let refused = cash().ensure_keeps_currency("EUR", true);
    assert!(
        matches!(refused, Err(AssetError::CashAssetNotEditable)),
        "{refused:?}"
    );
    let refused = equity("a1", true).ensure_keeps_currency("EUR", true);
    assert!(matches!(refused, Err(AssetError::Archived)), "{refused:?}");
}

// archive preserves all other fields (only is_archived flips).
#[test]
fn archive_preserves_other_fields() {
    let before = equity("a1", false);
    let after = before.clone().archive().unwrap();
    assert_eq!(after.id, before.id);
    assert_eq!(after.name, before.name);
    assert_eq!(after.class, before.class);
    assert_eq!(after.category.id, before.category.id);
    assert_eq!(after.currency, before.currency);
    assert_eq!(after.risk_level, before.risk_level);
    assert_eq!(after.reference, before.reference);
}

// unarchive preserves all other fields (only is_archived flips).
#[test]
fn unarchive_preserves_other_fields() {
    let before = equity("a1", true);
    let after = before.clone().unarchive().unwrap();
    assert_eq!(after.id, before.id);
    assert_eq!(after.name, before.name);
    assert_eq!(after.class, before.class);
    assert_eq!(after.category.id, before.category.id);
    assert_eq!(after.currency, before.currency);
    assert_eq!(after.risk_level, before.risk_level);
    assert_eq!(after.reference, before.reference);
}

// AST-024 — new() carries the interest_bearing opt-in through construction.
#[test]
fn new_carries_interest_bearing_flag() {
    let asset = Asset::new(
        AssetKind::Custom,
        "Euro Fund".into(),
        AssetClass::MutualFunds,
        AssetCategory::default(),
        "EUR".into(),
        2,
        "EUROFUND".into(),
        None,
        None,
        true,
    )
    .unwrap();
    assert!(asset.interest_bearing);
}

// AST-024 — update_from can set and clear interest_bearing like any other
// editable field.
#[test]
fn update_from_sets_and_clears_interest_bearing() {
    let flagged = equity("a1", false)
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
            interest_bearing: true,
        })
        .unwrap();
    assert!(flagged.interest_bearing);

    let cleared = flagged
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
    assert!(!cleared.interest_bearing);
}
