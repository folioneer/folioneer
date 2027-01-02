use super::*;
use crate::context::asset::Asset;

// AST-037 — what each kind's form asks for is the core's: the fields, the classes and
// the class preselected.
#[test]
fn ast_037_each_kind_says_what_its_form_asks_for() {
    let defaults = AssetCreationDefaults::current();
    let form = |kind: AssetKind| {
        defaults
            .kinds
            .iter()
            .find(|form| form.kind == kind)
            .expect("a form for the kind")
    };
    let classes = |kind: AssetKind| -> Vec<AssetClass> {
        form(kind)
            .classes
            .iter()
            .map(|entry| entry.class.clone())
            .collect()
    };

    assert_eq!(defaults.kind, AssetKind::Listed);
    assert_eq!(
        defaults
            .kinds
            .iter()
            .map(|form| form.kind)
            .collect::<Vec<_>>(),
        vec![AssetKind::Listed, AssetKind::Crypto, AssetKind::Custom],
        "cash is never offered"
    );

    let listed = form(AssetKind::Listed);
    assert!(listed.has_isin && listed.has_exchange && listed.has_lookup);
    assert!(!listed.proposes_reference);
    assert_eq!(listed.class, AssetClass::Stocks);
    assert!(!classes(AssetKind::Listed).contains(&AssetClass::DigitalAsset));
    assert!(!classes(AssetKind::Listed).contains(&AssetClass::Cash));

    let crypto = form(AssetKind::Crypto);
    assert!(!crypto.has_isin && !crypto.has_exchange && !crypto.has_lookup);
    assert!(!crypto.may_bear_interest && listed.may_bear_interest);
    assert_eq!(classes(AssetKind::Crypto), vec![AssetClass::DigitalAsset]);
    assert_eq!(crypto.class, AssetClass::DigitalAsset);

    let custom = form(AssetKind::Custom);
    assert!(!custom.has_isin && !custom.has_exchange && !custom.has_lookup);
    assert!(custom.proposes_reference);
    assert!(custom.may_bear_interest);
    assert_eq!(custom.class, AssetClass::RealEstate);
    assert_eq!(classes(AssetKind::Custom), classes(AssetKind::Listed));
}

// AST-037 — a form built from what the core says is accepted by the rules of its kind.
#[test]
fn ast_037_the_preselected_class_of_each_kind_is_one_its_rules_accept() {
    for form in AssetCreationDefaults::current().kinds {
        let created = Asset::new(
            form.kind,
            "Some asset".to_string(),
            form.class.clone(),
            "EUR".to_string(),
            3,
            "REF".to_string(),
            form.has_isin.then(|| "US0378331005".to_string()),
            None,
            false,
        );
        assert!(created.is_ok(), "{}: {created:?}", form.kind);
    }
}

// AST-038 — the reference proposed from a name.
#[test]
fn ast_038_a_reference_is_proposed_from_the_name() {
    assert_eq!(
        proposed_reference("SCPI Pierval Santé"),
        "SCPI-PIERVAL-SANTE"
    );
    assert_eq!(
        proposed_reference("  Appartement — Paris 15e (T2) "),
        "APPARTEMENT-PARIS-15E-T2"
    );
    assert_eq!(proposed_reference("Œuvre d'art"), "ŒUVRE-D-ART");
    assert_eq!(proposed_reference("Straße 5"), "STRASSE-5");
    assert_eq!(proposed_reference("--"), "");
    assert_eq!(proposed_reference(""), "");
}

// AST-038 — a mark that belongs to a letter of another script is not an accent: two
// names that differ by it keep two references.
#[test]
fn ast_038_a_name_in_another_script_keeps_its_letters_whole() {
    assert_eq!(proposed_reference("Газпром Нефть"), "ГАЗПРОМ-НЕФТЬ");
    assert_eq!(proposed_reference("Йошкар"), "ЙОШКАР");
    assert_eq!(proposed_reference("삼성 전자"), "삼성-전자");
    assert_eq!(proposed_reference("がく"), "がく");
    assert_ne!(proposed_reference("がく"), proposed_reference("かく"));
    assert_eq!(proposed_reference("不動産 東京"), "不動産-東京");
}

// AST-034 — the kind of an asset that carries none.
#[test]
fn ast_034_the_class_then_the_isin_decide_the_kind_of_an_asset_that_carries_none() {
    assert_eq!(AssetKind::of(&AssetClass::Cash, None), AssetKind::Cash);
    assert_eq!(
        AssetKind::of(&AssetClass::DigitalAsset, Some("US0378331005")),
        AssetKind::Crypto
    );
    assert_eq!(
        AssetKind::of(&AssetClass::Stocks, Some("US0378331005")),
        AssetKind::Listed
    );
    assert_eq!(
        AssetKind::of(&AssetClass::Stocks, Some("  ")),
        AssetKind::Custom
    );
    assert_eq!(
        AssetKind::of(&AssetClass::RealEstate, None),
        AssetKind::Custom
    );
}

// AST-034A — an asset added without its kind is crypto or listed by its class, never custom.
#[test]
fn ast_034a_an_asset_added_without_its_kind_is_never_custom() {
    assert_eq!(
        AssetKind::of_added(&AssetClass::DigitalAsset),
        AssetKind::Crypto
    );
    for class in [
        AssetClass::Stocks,
        AssetClass::Bonds,
        AssetClass::MutualFunds,
        AssetClass::RealEstate,
    ] {
        assert_eq!(AssetKind::of_added(&class), AssetKind::Listed, "{class}");
    }
}

// R3 — the risk level a new asset of each class starts at.
#[test]
fn each_class_has_its_default_risk() {
    let expected = [
        (AssetClass::Cash, 1),
        (AssetClass::Bonds, 2),
        (AssetClass::RealEstate, 2),
        (AssetClass::MutualFunds, 3),
        (AssetClass::ETF, 3),
        (AssetClass::ETP, 3),
        (AssetClass::Stocks, 4),
        (AssetClass::DigitalAsset, 5),
        (AssetClass::Derivatives, 5),
    ];
    for (class, risk) in expected {
        assert_eq!(class.default_risk(), risk, "{class:?}");
    }
}
