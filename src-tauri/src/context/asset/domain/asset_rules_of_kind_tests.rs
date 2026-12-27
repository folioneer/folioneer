use super::*;

const ISIN: &str = "US0378331005";

fn build(
    kind: AssetKind,
    class: AssetClass,
    reference: &str,
    isin: Option<&str>,
    exchange_code: Option<&str>,
    currency: &str,
) -> StdResult<Asset, AssetError> {
    Asset::new(
        kind,
        "Some asset".to_string(),
        class,
        AssetCategory::default(),
        currency.to_string(),
        3,
        reference.to_string(),
        isin.map(str::to_string),
        exchange_code.map(|code| exchange::lookup(code).expect("a curated exchange")),
        false,
    )
}

// AST-031 — a listed asset has an ISIN; its exchange is optional.
#[test]
fn ast_031_a_listed_asset_without_an_isin_is_refused() {
    let refused = build(
        AssetKind::Listed,
        AssetClass::Stocks,
        "AAPL",
        None,
        Some("XNAS"),
        "USD",
    );
    assert!(matches!(refused, Err(AssetError::IsinRequired)));

    let listed = build(
        AssetKind::Listed,
        AssetClass::Stocks,
        "AAPL",
        Some(ISIN),
        None,
        "USD",
    )
    .expect("a listed asset with an ISIN and no exchange");
    assert_eq!(listed.kind, AssetKind::Listed);
}

// AST-031 — a crypto or a custom asset has neither ISIN nor exchange.
#[test]
fn ast_031_a_crypto_or_custom_asset_with_an_isin_or_an_exchange_is_refused() {
    for (kind, class) in [
        (AssetKind::Crypto, AssetClass::DigitalAsset),
        (AssetKind::Custom, AssetClass::RealEstate),
    ] {
        assert!(matches!(
            build(kind, class.clone(), "REF", Some(ISIN), None, "EUR"),
            Err(AssetError::IsinNotAllowed { kind: refused }) if refused == kind
        ));
        assert!(matches!(
            build(kind, class.clone(), "REF", None, Some("XPAR"), "EUR"),
            Err(AssetError::ExchangeNotAllowed { kind: refused }) if refused == kind
        ));
        let accepted = build(kind, class, "REF", None, None, "EUR").expect("neither");
        assert_eq!(accepted.kind, kind);
    }
}

// AST-031 — the Cash class goes with the cash kind and the digital-asset class with the
// crypto kind, and neither with another.
#[test]
fn ast_031_a_class_and_a_kind_that_do_not_go_together_are_refused() {
    for (kind, class) in [
        (AssetKind::Cash, AssetClass::Stocks),
        (AssetKind::Crypto, AssetClass::Stocks),
        (AssetKind::Listed, AssetClass::DigitalAsset),
        (AssetKind::Custom, AssetClass::Cash),
    ] {
        let isin = (kind == AssetKind::Listed).then_some(ISIN);
        assert!(
            matches!(
                build(kind, class.clone(), "REF", isin, None, "EUR"),
                Err(AssetError::ClassNotAllowed { kind: refused, class: of })
                    if refused == kind && of == class
            ),
            "{kind} with {class}"
        );
    }
    let cash = build(AssetKind::Cash, AssetClass::Cash, "EUR", None, None, "EUR")
        .expect("the application's cash");
    assert_eq!(cash.kind_problem(), None);
}

// AST-031 — changing an asset checks the rules of the kind it is given.
#[test]
fn ast_031_an_edit_is_held_to_the_rules_of_the_kind_it_gives() {
    let custom = build(
        AssetKind::Custom,
        AssetClass::Stocks,
        "AAPL",
        None,
        None,
        "USD",
    )
    .expect("custom");
    let edit = |kind: AssetKind, isin: Option<&str>| {
        custom.clone().update_from(AssetEdit {
            kind,
            name: "Apple".to_string(),
            class: AssetClass::Stocks,
            category: AssetCategory::default(),
            currency: "USD".to_string(),
            risk_level: 3,
            reference: "AAPL".to_string(),
            isin: isin.map(str::to_string),
            exchange: None,
            interest_bearing: false,
        })
    };
    assert!(matches!(
        edit(AssetKind::Custom, Some(ISIN)),
        Err(AssetError::IsinNotAllowed {
            kind: AssetKind::Custom
        })
    ));
    assert!(matches!(
        edit(AssetKind::Listed, None),
        Err(AssetError::IsinRequired)
    ));
    let listed = edit(AssetKind::Listed, Some(ISIN)).expect("the kind may change");
    assert_eq!(listed.kind, AssetKind::Listed);
    assert_eq!(listed.id, custom.id);
}

// AST-031 — a user's asset is never edited into the application's cash, by its kind or
// by its class.
#[test]
fn ast_031_an_edit_never_makes_an_asset_the_application_s_cash() {
    let custom = build(
        AssetKind::Custom,
        AssetClass::Stocks,
        "MINE",
        None,
        None,
        "EUR",
    )
    .expect("custom");
    for (kind, class) in [
        (AssetKind::Cash, AssetClass::Cash),
        (AssetKind::Cash, AssetClass::Stocks),
        (AssetKind::Custom, AssetClass::Cash),
    ] {
        let edited = custom.clone().update_from(AssetEdit {
            kind,
            name: "Mine".to_string(),
            class,
            category: AssetCategory::default(),
            currency: "EUR".to_string(),
            risk_level: 1,
            reference: "EUR".to_string(),
            isin: None,
            exchange: None,
            interest_bearing: false,
        });
        assert!(matches!(edited, Err(AssetError::CashAssetNotEditable)));
    }
}

// AST-035 — an asset restored from storage may break a rule of its kind, and says which.
#[test]
fn ast_035_a_stored_asset_names_the_rule_of_its_kind_it_breaks() {
    let custom_on_an_exchange = Asset::restore(
        "a1".to_string(),
        AssetKind::Custom,
        "Old".to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "EUR".to_string(),
        3,
        "OLD".to_string(),
        None,
        false,
        exchange::lookup("XPAR"),
        false,
        false,
    );
    assert_eq!(
        custom_on_an_exchange.kind_problem(),
        Some(KindProblem::ExchangeNotAllowed)
    );
    let listed_without_an_isin = Asset {
        kind: AssetKind::Listed,
        exchange: None,
        ..custom_on_an_exchange.clone()
    };
    assert_eq!(
        listed_without_an_isin.kind_problem(),
        Some(KindProblem::IsinRequired)
    );
    let custom_with_an_isin = Asset {
        isin: Some(ISIN.to_string()),
        exchange: None,
        ..custom_on_an_exchange.clone()
    };
    assert_eq!(
        custom_with_an_isin.kind_problem(),
        Some(KindProblem::IsinNotAllowed)
    );
    let crypto_of_another_class = Asset {
        kind: AssetKind::Crypto,
        exchange: None,
        ..custom_on_an_exchange
    };
    assert_eq!(
        crypto_of_another_class.kind_problem(),
        Some(KindProblem::ClassNotAllowed)
    );
}

// AST-032 — two listed assets are the same when they share ISIN, exchange and currency.
#[test]
fn ast_032_two_listings_are_the_same_only_with_isin_exchange_and_currency() {
    let listing = |exchange_code: Option<&str>, currency: &str| {
        build(
            AssetKind::Listed,
            AssetClass::Stocks,
            "ASML",
            Some(ISIN),
            exchange_code,
            currency,
        )
        .expect("listed")
    };
    let amsterdam = listing(Some("XAMS"), "EUR");
    assert!(amsterdam.is_same_as(&listing(Some("XAMS"), "EUR")));
    assert!(!amsterdam.is_same_as(&listing(Some("XNAS"), "EUR")));
    assert!(!amsterdam.is_same_as(&listing(Some("XAMS"), "USD")));
    assert!(!amsterdam.is_same_as(&listing(None, "EUR")));
    assert!(listing(None, "EUR").is_same_as(&listing(None, "EUR")));
    assert!(!amsterdam.is_same_as(&amsterdam));
}

// AST-032 — two crypto assets are the same by symbol, two custom ones by reference,
// without case; assets of two kinds are never the same.
#[test]
fn ast_032_crypto_and_custom_assets_are_the_same_by_reference_within_their_kind() {
    let crypto = |symbol: &str| {
        build(
            AssetKind::Crypto,
            AssetClass::DigitalAsset,
            symbol,
            None,
            None,
            "EUR",
        )
        .expect("crypto")
    };
    let custom = |reference: &str, currency: &str| {
        build(
            AssetKind::Custom,
            AssetClass::RealEstate,
            reference,
            None,
            None,
            currency,
        )
        .expect("custom")
    };
    assert!(crypto("BTC").is_same_as(&crypto("btc")));
    assert!(!crypto("BTC").is_same_as(&crypto("ETH")));
    assert!(custom("flat-paris", "EUR").is_same_as(&custom("FLAT-PARIS", "USD")));
    assert!(!custom("FLAT-PARIS", "EUR").is_same_as(&custom("FLAT-LYON", "EUR")));
    assert!(!crypto("BTC").is_same_as(&custom("BTC", "EUR")));
}

// AST-032 — the application's cash is never compared.
#[test]
fn ast_032_cash_is_never_the_same_as_another_asset() {
    let cash = |id: &str| Asset {
        id: id.to_string(),
        ..build(AssetKind::Cash, AssetClass::Cash, "EUR", None, None, "EUR").expect("cash")
    };
    assert!(!cash("system-cash-eur").is_same_as(&cash("another")));
}

// AST-039 — another listing of the same instrument: listed, the same ISIN, another asset.
#[test]
fn ast_039_two_listed_assets_sharing_an_isin_are_listings_of_one_instrument() {
    let asset = |id: &str, kind: AssetKind, isin: Option<&str>| {
        Asset::restore(
            id.to_string(),
            kind,
            "ASML".to_string(),
            AssetClass::Stocks,
            AssetCategory::default(),
            "EUR".to_string(),
            4,
            "ASML".to_string(),
            isin.map(str::to_string),
            false,
            None,
            false,
            false,
        )
    };
    let amsterdam = asset("ams", AssetKind::Listed, Some("NL0010273215"));
    assert!(amsterdam.is_another_listing_of(&asset(
        "nas",
        AssetKind::Listed,
        Some("NL0010273215")
    )));
    assert!(!amsterdam.is_another_listing_of(&amsterdam));
    assert!(!amsterdam.is_another_listing_of(&asset(
        "other",
        AssetKind::Listed,
        Some("US0378331005")
    )));
    assert!(!amsterdam.is_another_listing_of(&asset("custom", AssetKind::Custom, None)));
    assert!(
        !asset("crypto", AssetKind::Crypto, Some("NL0010273215")).is_another_listing_of(&amsterdam)
    );
}

// AST-024 — a crypto asset is refused the mark of an asset that bears interest, when it is
// created and when it is edited; every other kind of a user's asset takes it.
#[test]
fn ast_024_a_crypto_asset_is_refused_the_interest_flag() {
    let new = |kind, class, isin: Option<&str>, flag| {
        Asset::new(
            kind,
            "Some asset".to_string(),
            class,
            AssetCategory::default(),
            "EUR".to_string(),
            3,
            "REF".to_string(),
            isin.map(str::to_string),
            None,
            flag,
        )
    };
    let edited = |asset: Asset, kind, class| {
        asset.update_from(AssetEdit {
            kind,
            name: "Some asset".to_string(),
            class,
            category: AssetCategory::default(),
            currency: "EUR".to_string(),
            risk_level: 3,
            reference: "REF".to_string(),
            isin: None,
            exchange: None,
            interest_bearing: true,
        })
    };
    let refused = |result: StdResult<Asset, AssetError>| {
        matches!(
            result,
            Err(AssetError::InterestNotAllowed {
                kind: AssetKind::Crypto
            })
        )
    };

    assert!(refused(new(
        AssetKind::Crypto,
        AssetClass::DigitalAsset,
        None,
        true
    )));
    assert!(new(AssetKind::Listed, AssetClass::Bonds, Some(ISIN), true).is_ok());

    let crypto = new(AssetKind::Crypto, AssetClass::DigitalAsset, None, false).expect("a crypto");
    assert!(refused(edited(
        crypto,
        AssetKind::Crypto,
        AssetClass::DigitalAsset
    )));
    let custom = new(AssetKind::Custom, AssetClass::MutualFunds, None, true).expect("a fund");
    assert!(refused(edited(
        custom,
        AssetKind::Crypto,
        AssetClass::DigitalAsset
    )));
}

// AST-024 — a crypto asset marked before the rule keeps its mark while it is not edited, and is
// not one to settle.
#[test]
fn ast_024_a_crypto_asset_marked_before_the_rule_keeps_its_flag() {
    let stored = Asset::restore(
        "a1".to_string(),
        AssetKind::Crypto,
        "Some coin".to_string(),
        AssetClass::DigitalAsset,
        AssetCategory::default(),
        "EUR".to_string(),
        5,
        "COIN".to_string(),
        None,
        false,
        None,
        false,
        true,
    );
    assert_eq!(stored.kind_problem(), None);
    let archived = stored.archive().expect("archived");
    assert!(archived.interest_bearing);
}
