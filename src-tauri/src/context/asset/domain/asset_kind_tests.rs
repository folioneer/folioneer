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

// AST-034 — the kind of an asset that carries none.
#[test]
fn ast_034_the_class_then_the_isin_decide_the_kind_of_an_asset_that_carries_none() {
    assert_eq!(AssetKind::of(&AssetClass::Cash, None), AssetKind::Cash);
    assert_eq!(
        AssetKind::of(&AssetClass::DigitalAsset, Some(ISIN)),
        AssetKind::Crypto
    );
    assert_eq!(
        AssetKind::of(&AssetClass::Stocks, Some(ISIN)),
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
        custom.clone().update_from(
            kind,
            "Apple".to_string(),
            AssetClass::Stocks,
            AssetCategory::default(),
            "USD".to_string(),
            3,
            "AAPL".to_string(),
            isin.map(str::to_string),
            None,
            false,
        )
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
        let edited = custom.clone().update_from(
            kind,
            "Mine".to_string(),
            class,
            AssetCategory::default(),
            "EUR".to_string(),
            1,
            "EUR".to_string(),
            None,
            None,
            false,
        );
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
