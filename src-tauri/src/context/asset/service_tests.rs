use super::*;
use crate::context::asset::{
    AssetClass, AssetError, CreateAssetDTO, MockAssetCategoryRepository, MockAssetPriceRepository,
    MockAssetRepository,
};
use std::sync::Arc;

fn make_svc(
    ar: MockAssetRepository,
    cr: MockAssetCategoryRepository,
    pr: MockAssetPriceRepository,
) -> AssetService {
    AssetService::new(Box::new(ar), Box::new(cr), Box::new(pr))
}

fn make_asset(id: &str, archived: bool) -> Asset {
    Asset::restore(
        id.to_string(),
        AssetKind::Custom,
        "Test Asset".to_string(),
        AssetClass::Stocks,
        make_category(),
        "USD".to_string(),
        1,
        "REF".to_string(),
        None,
        archived,
        None,
        false,
        false,
    )
}

fn make_cash_asset(id: &str) -> Asset {
    Asset::restore(
        id.to_string(),
        AssetKind::Cash,
        "Cash".to_string(),
        AssetClass::Cash,
        make_category(),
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

fn make_category() -> AssetCategory {
    AssetCategory::from_storage(
        SYSTEM_CATEGORY_ID.to_string(),
        "generic.uncategorized".to_string(),
    )
}

fn make_price(asset_id: &str, date: &str, price: i64) -> AssetPrice {
    AssetPrice::restore(
        asset_id.to_string(),
        date.to_string(),
        price,
        AssetPriceSource::Manual,
    )
}

/// Mock asset_repo wired to satisfy `ensure_asset_writable_for_price` for
/// the price-mutation tests: returns a non-archived asset on `get_by_id`.
fn ar_with_writable_asset(id: &'static str) -> MockAssetRepository {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(move |_| Ok(Some(make_asset(id, false))));
    ar
}

fn base_dto(name: &str) -> CreateAssetDTO {
    CreateAssetDTO {
        kind: None,
        name: name.to_string(),
        reference: "REF-001".to_string(),
        isin: None,
        class: AssetClass::Stocks,
        currency: "USD".to_string(),
        risk_level: 1,
        category_id: SYSTEM_CATEGORY_ID.to_string(),
        exchange: None,
        interest_bearing: false,
    }
}

// TRX-064 — a purchase or a sale can be recorded on every asset but a Cash Asset,
// archived ones included.
#[tokio::test]
async fn trx_064_non_cash_assets_leave_out_cash_only() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived().returning(|| {
        Ok(vec![
            make_asset("aapl", false),
            make_cash_asset("system-cash-usd"),
            make_asset("old", true),
        ])
    });
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let ids: Vec<String> = svc
        .get_non_cash_assets()
        .await
        .expect("assets")
        .into_iter()
        .map(|asset| asset.id)
        .collect();

    assert_eq!(ids, vec!["aapl", "old"]);
}

// CSH-015 — a Cash Asset is the application's to seed: creating one is refused, and
// nothing is written.
#[tokio::test]
async fn csh_015_creating_an_asset_in_the_cash_class_is_refused() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let err = svc
        .create_asset(CreateAssetDTO {
            class: AssetClass::Cash,
            ..base_dto("Euro")
        })
        .await
        .unwrap_err();

    assert!(
        matches!(err, AssetError::CashAssetNotEditable),
        "got: {err}"
    );
    assert!(!AssetClass::user_addable().contains(&AssetClass::Cash));
}

fn named(name: &str, reference: &str) -> NamedAsset {
    NamedAsset {
        name: name.to_string(),
        reference: reference.to_string(),
        kind: None,
        class: AssetClass::ETF,
        currency: "EUR".to_string(),
        isin: None,
        exchange_code: None,
        risk_level: None,
        category_name: None,
        interest_bearing: false,
    }
}

// CLI-026 — what is left out is decided here: the class's risk level, the system
// category, no interest.
#[tokio::test]
async fn cli_026_a_named_asset_takes_the_class_risk_and_the_system_category() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(|| Ok(vec![make_asset("aapl", false)]));
    ar.expect_create()
        .withf(|a| {
            a.name == "World"
                && a.risk_level == AssetClass::ETF.default_risk()
                && a.category.id == SYSTEM_CATEGORY_ID
                && !a.interest_bearing
                && a.exchange.is_none()
        })
        .times(1)
        .return_once(Ok);
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .withf(|id| id == SYSTEM_CATEGORY_ID)
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

    let added = svc
        .add_named_asset(named("World", "cw8"))
        .await
        .expect("added");

    assert_eq!(added.asset.reference, "CW8");
    assert!(!added.reference_shared);
}

fn listed(id: &str, exchange_code: &str, archived: bool) -> Asset {
    Asset {
        kind: AssetKind::Listed,
        name: format!("ASML on {exchange_code}"),
        reference: "ASML".to_string(),
        isin: Some("US0378331005".to_string()),
        exchange: super::super::domain::exchange::lookup(exchange_code),
        ..make_asset(id, archived)
    }
}

fn listed_dto(exchange_code: &str) -> CreateAssetDTO {
    CreateAssetDTO {
        kind: Some(AssetKind::Listed),
        reference: "asml".to_string(),
        isin: Some("us0378331005".to_string()),
        exchange: super::super::domain::exchange::lookup(exchange_code),
        ..base_dto("ASML Holding")
    }
}

// AST-032 — a second identical asset is refused, naming the one that exists, even
// archived; the same ISIN on another exchange is another asset.
#[tokio::test]
async fn ast_032_creating_the_same_asset_twice_is_refused_naming_the_existing_one() {
    let svc_holding = |existing: Asset| {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(move || Ok(vec![existing.clone()]));
        ar.expect_create().returning(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .returning(|_| Ok(Some(make_category())));
        make_svc(ar, cr, MockAssetPriceRepository::new())
    };

    let refused = svc_holding(listed("old", "XAMS", true))
        .create_asset(listed_dto("XAMS"))
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        AssetError::AssetAlreadyExists { existing_id, existing_name }
            if existing_id == "old" && existing_name == "ASML on XAMS"
    ));

    let other_exchange = svc_holding(listed("old", "XAMS", false))
        .create_asset(listed_dto("XNAS"))
        .await
        .expect("AST-032: the same ISIN on another exchange is another asset");
    assert_eq!(other_exchange.kind, AssetKind::Listed);
}

// AST-034 — a kind left out is the one the class and the ISIN make; a kind given is
// held to its rules.
#[tokio::test]
async fn ast_034_a_kind_left_out_is_decided_and_a_kind_given_is_checked() {
    let svc = || {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create().returning(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .returning(|_| Ok(Some(make_category())));
        make_svc(ar, cr, MockAssetPriceRepository::new())
    };
    let decided = svc()
        .create_asset(CreateAssetDTO {
            kind: None,
            ..listed_dto("XAMS")
        })
        .await
        .expect("an ISIN makes it listed");
    assert_eq!(decided.kind, AssetKind::Listed);

    let crypto = svc()
        .create_asset(CreateAssetDTO {
            class: AssetClass::DigitalAsset,
            reference: "btc".to_string(),
            ..base_dto("Bitcoin")
        })
        .await
        .expect("the digital-asset class makes it crypto");
    assert_eq!(crypto.kind, AssetKind::Crypto);

    let refused = svc()
        .create_asset(CreateAssetDTO {
            isin: None,
            ..listed_dto("XAMS")
        })
        .await
        .unwrap_err();
    assert!(matches!(refused, AssetError::IsinRequired));
}

// AST-032 — an edit that makes an asset the same as another is refused; an edit of the
// asset itself is not compared with itself. A kind left out is kept.
#[tokio::test]
async fn ast_032_an_edit_is_refused_when_it_makes_the_asset_the_same_as_another() {
    let svc = || {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_by_id()
            .returning(|_| Ok(Some(listed("mine", "XNAS", false))));
        ar.expect_get_all_including_archived().returning(|| {
            Ok(vec![
                listed("mine", "XNAS", false),
                listed("other", "XAMS", false),
            ])
        });
        ar.expect_update().returning(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .returning(|_| Ok(Some(make_category())));
        make_svc(ar, cr, MockAssetPriceRepository::new())
    };
    let edit = |exchange_code: &str| UpdateAssetDTO {
        asset_id: "mine".to_string(),
        kind: None,
        name: "ASML".to_string(),
        reference: "ASML".to_string(),
        isin: Some("US0378331005".to_string()),
        class: AssetClass::Stocks,
        currency: "USD".to_string(),
        risk_level: 4,
        category_id: SYSTEM_CATEGORY_ID.to_string(),
        exchange: super::super::domain::exchange::lookup(exchange_code),
        interest_bearing: false,
    };

    let refused = svc().update_asset(edit("XAMS")).await.unwrap_err();
    assert!(matches!(
        refused,
        AssetError::AssetAlreadyExists { existing_id, .. } if existing_id == "other"
    ));

    let kept = svc()
        .update_asset(edit("XNAS"))
        .await
        .expect("an asset is not the same as itself");
    assert_eq!(kept.kind, AssetKind::Listed);
}

// AST-039 — the other listings of an instrument are reported for each of its listings,
// by exchange then currency; an archived listing is not one to point at, but is told
// of the active ones.
#[tokio::test]
async fn ast_039_each_listing_is_told_of_the_other_active_listings_of_its_instrument() {
    let alone = Asset {
        isin: Some("IE00B53L3W79".to_string()),
        ..listed("alone", "XPAR", false)
    };
    let held = vec![
        listed("nasdaq", "XNAS", false),
        listed("amsterdam", "XAMS", false),
        listed("paris-archived", "XPAR", true),
        alone,
        make_asset("custom", false),
    ];
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(move || Ok(held.clone()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let listings = svc.other_listings().await.expect("listings");

    let told: Vec<(&str, Vec<&str>)> = listings
        .iter()
        .map(|entry| {
            (
                entry.asset_id.as_str(),
                entry
                    .others
                    .iter()
                    .map(|other| other.asset_id.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        told,
        vec![
            ("nasdaq", vec!["amsterdam"]),
            ("amsterdam", vec!["nasdaq"]),
            ("paris-archived", vec!["amsterdam", "nasdaq"]),
        ]
    );
    assert_eq!(listings[0].others[0].reference, "ASML");
    assert_eq!(listings[0].others[0].currency, "USD");
}

// AST-039 — the other listings come by exchange label then currency, a listing on no
// exchange first.
#[tokio::test]
async fn ast_039_other_listings_come_by_exchange_then_currency() {
    let on = |id: &str, exchange_code: Option<&str>, currency: &str| Asset {
        exchange: exchange_code.and_then(super::super::domain::exchange::lookup),
        currency: currency.to_string(),
        ..listed(id, "XAMS", false)
    };
    let held = vec![
        on("me", Some("XPAR"), "EUR"),
        on("nasdaq-usd", Some("XNAS"), "USD"),
        on("amsterdam-usd", Some("XAMS"), "USD"),
        on("amsterdam-eur", Some("XAMS"), "EUR"),
        on("nowhere", None, "EUR"),
    ];
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(move || Ok(held.clone()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let listings = svc.other_listings().await.expect("listings");

    let mine: Vec<&str> = listings
        .iter()
        .find(|entry| entry.asset_id == "me")
        .expect("my listings")
        .others
        .iter()
        .map(|other| other.asset_id.as_str())
        .collect();
    assert_eq!(
        mine,
        vec!["nowhere", "amsterdam-eur", "amsterdam-usd", "nasdaq-usd"]
    );
    assert_eq!(svc.propose_reference("Flat, Paris"), "FLAT-PARIS");
}

// AST-035 — the assets the rules would refuse today are reported, each with the first
// rule it breaks; an asset in order is not.
#[tokio::test]
async fn ast_035_the_assets_the_rules_would_refuse_are_reported_with_their_problem() {
    let custom_on_an_exchange = Asset {
        exchange: super::super::domain::exchange::lookup("XPAR"),
        reference: "OLD".to_string(),
        ..make_asset("on-exchange", false)
    };
    let twin = |id: &str| Asset {
        reference: "TWIN".to_string(),
        ..make_asset(id, id == "twin-archived")
    };
    let in_order = Asset {
        reference: "FINE".to_string(),
        ..make_asset("fine", false)
    };
    let held = vec![
        custom_on_an_exchange,
        twin("twin-a"),
        twin("twin-archived"),
        in_order,
        make_cash_asset("system-cash-eur"),
    ];
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(move || Ok(held.clone()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let to_settle = svc.assets_to_settle().await.expect("report");

    let reported: Vec<(&str, String)> = to_settle
        .iter()
        .map(|entry| {
            let problem = match &entry.problem {
                KindProblem::SameAsAnother { other_id, .. } => other_id.clone(),
                other => format!("{other:?}"),
            };
            (entry.asset.id.as_str(), problem)
        })
        .collect();
    assert_eq!(
        reported,
        vec![
            ("on-exchange", "ExchangeNotAllowed".to_string()),
            ("twin-a", "twin-archived".to_string()),
            ("twin-archived", "twin-a".to_string()),
        ]
    );
}

// AST-032 / CLI-026 — a reference another asset has is allowed — one ticker, several
// markets — and reported; a new reference is not.
#[tokio::test]
async fn cli_026_a_shared_reference_is_added_and_reported() {
    for (reference, shared) in [(" ref ", true), ("NEW", false)] {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived().returning(|| {
            Ok(vec![Asset {
                kind: AssetKind::Listed,
                isin: Some("US0378331005".to_string()),
                ..make_asset("old", true)
            }])
        });
        ar.expect_create().times(1).return_once(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        cr.expect_get_by_id()
            .return_once(|_| Ok(Some(make_category())));
        let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

        let added = svc
            .add_named_asset(NamedAsset {
                isin: Some("IE00B53L3W79".to_string()),
                ..named("Other listing", reference)
            })
            .await
            .expect("added");

        assert_eq!(added.reference_shared, shared, "{reference}");
    }
}

// CLI-026 — a category is found by its name and an exchange by its code, case ignored;
// one that does not exist is refused.
#[tokio::test]
async fn cli_026_a_category_and_an_exchange_are_found_by_what_was_typed() {
    let svc_with = |category: Option<AssetCategory>| {
        let mut ar = MockAssetRepository::new();
        ar.expect_get_all_including_archived()
            .returning(|| Ok(vec![]));
        ar.expect_create().returning(Ok);
        let mut cr = MockAssetCategoryRepository::new();
        let found = category.clone();
        cr.expect_find_by_name()
            .withf(|name| name == "Tech")
            .returning(move |_| Ok(found.clone()));
        cr.expect_get_by_id()
            .returning(move |_| Ok(category.clone()));
        make_svc(ar, cr, MockAssetPriceRepository::new())
    };
    let tech = AssetCategory::from_storage("cat-tech".to_string(), "Tech".to_string());

    let asset = svc_with(Some(tech))
        .add_named_asset(NamedAsset {
            category_name: Some(" Tech ".to_string()),
            exchange_code: Some("xpar".to_string()),
            risk_level: Some(2),
            isin: Some("IE00B53L3W79".to_string()),
            ..named("World", "CW8")
        })
        .await
        .expect("added")
        .asset;
    assert_eq!(asset.category.id, "cat-tech");
    assert_eq!(
        asset.exchange.map(|exchange| exchange.code),
        Some("XPAR".to_string())
    );
    assert_eq!(asset.risk_level, 2);

    let unknown_category = svc_with(None)
        .add_named_asset(NamedAsset {
            category_name: Some("Tech".to_string()),
            ..named("World", "CW8")
        })
        .await
        .unwrap_err();
    assert!(matches!(
        unknown_category,
        AssetError::CategoryNameNotFound { name } if name == "Tech"
    ));

    let unknown_exchange = svc_with(None)
        .add_named_asset(NamedAsset {
            exchange_code: Some("nope".to_string()),
            ..named("World", "CW8")
        })
        .await
        .unwrap_err();
    assert!(matches!(
        unknown_exchange,
        AssetError::InvalidExchange { exchange_code } if exchange_code == "NOPE"
    ));
}

// R1 — empty name is rejected
#[tokio::test]
async fn test_create_asset_rejects_empty_name() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .create_asset(CreateAssetDTO {
            name: "".to_string(),
            ..base_dto("ignored")
        })
        .await
        .unwrap_err();
    assert!(matches!(&err, AssetError::NameEmpty), "got: {err}");
}

// R1 — empty reference is rejected
#[tokio::test]
async fn test_create_asset_rejects_empty_reference() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .create_asset(CreateAssetDTO {
            reference: "".to_string(),
            isin: None,
            ..base_dto("Bond")
        })
        .await
        .unwrap_err();
    assert!(matches!(&err, AssetError::ReferenceEmpty), "got: {err}");
}

// R1 — invalid currency is rejected
#[tokio::test]
async fn test_create_asset_rejects_invalid_currency() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .create_asset(CreateAssetDTO {
            currency: "INVALID".to_string(),
            ..base_dto("Bond")
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&err, AssetError::InvalidCurrency { .. }),
        "got: {err}"
    );
}

// R1 — risk level out of range is rejected
#[tokio::test]
async fn test_create_asset_rejects_invalid_risk_level() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .create_asset(CreateAssetDTO {
            risk_level: 6,
            ..base_dto("Bond")
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&err, AssetError::InvalidRiskLevel { .. }),
        "got: {err}"
    );
}

// R4 — service normalizes reference to uppercase before passing to asset_repo.create
#[tokio::test]
async fn test_create_asset_normalizes_reference_to_uppercase() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(|| Ok(vec![]));
    ar.expect_create()
        .withf(|a| a.reference == "AAPL")
        .times(1)
        .return_once(Ok);
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
    let asset = svc
        .create_asset(CreateAssetDTO {
            reference: "aapl".to_string(),
            isin: None,
            ..base_dto("Apple")
        })
        .await
        .unwrap();
    assert_eq!(asset.reference, "AAPL");
}

// R4 — service trims reference spaces before passing to asset_repo.create
#[tokio::test]
async fn test_create_asset_normalizes_reference_trims_spaces() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(|| Ok(vec![]));
    ar.expect_create()
        .withf(|a| a.reference == "AAPL")
        .times(1)
        .return_once(Ok);
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
    let asset = svc
        .create_asset(CreateAssetDTO {
            reference: "  AAPL  ".to_string(),
            isin: None,
            ..base_dto("Apple")
        })
        .await
        .unwrap();
    assert_eq!(asset.reference, "AAPL");
}

// AST-024 — create_asset passes the interest_bearing opt-in through to the
// persisted aggregate.
#[tokio::test]
async fn test_create_asset_passes_interest_bearing_flag() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(|| Ok(vec![]));
    ar.expect_create()
        .withf(|a| a.interest_bearing)
        .times(1)
        .return_once(Ok);
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
    let asset = svc
        .create_asset(CreateAssetDTO {
            interest_bearing: true,
            ..base_dto("Euro Fund")
        })
        .await
        .unwrap();
    assert!(asset.interest_bearing);
}

// R5/R6 — updating an archived asset is rejected
#[tokio::test]
async fn test_update_archived_asset_is_rejected() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", true))));
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
    let err = svc
        .update_asset(UpdateAssetDTO {
            kind: None,
            asset_id: "asset-id".to_string(),
            name: "Apple Updated".to_string(),
            reference: "AAPL".to_string(),
            isin: None,
            class: AssetClass::Stocks,
            currency: "USD".to_string(),
            risk_level: 4,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap_err();
    assert!(matches!(&err, AssetError::Archived), "got: {err}");
}

// R6 — service calls asset_repo.archive with the correct id
#[tokio::test]
async fn test_archive_asset_delegates_to_repo() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    ar.expect_archive()
        .withf(|id| id == "asset-id")
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    svc.archive_asset("asset-id").await.unwrap();
}

// R18 — service calls asset_repo.unarchive with the correct id
#[tokio::test]
async fn test_unarchive_asset_delegates_to_repo() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("asset-id", true))));
    ar.expect_unarchive()
        .withf(|id| id == "asset-id")
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    svc.unarchive_asset("asset-id").await.unwrap();
}

// MKT-156 — service calls asset_repo.block_price_refresh with the correct id
#[tokio::test]
async fn test_block_price_refresh_delegates_to_repo() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    ar.expect_block_price_refresh()
        .withf(|id| id == "asset-id")
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    svc.block_price_refresh("asset-id").await.unwrap();
}

// MKT-156 — service calls asset_repo.unblock_price_refresh with the correct id
#[tokio::test]
async fn test_unblock_price_refresh_delegates_to_repo() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    ar.expect_unblock_price_refresh()
        .withf(|id| id == "asset-id")
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    svc.unblock_price_refresh("asset-id").await.unwrap();
}

// MKT-154 / CSH-016 — service rejects locking the system Cash Asset; no repo write
#[tokio::test]
async fn test_block_price_refresh_rejects_cash_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_cash_asset("cash-usd"))));
    ar.expect_block_price_refresh().times(0);
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.block_price_refresh("cash-usd").await.unwrap_err();
    assert!(matches!(err, AssetError::CashAssetNotEditable));
}

// R7 — get_all_assets delegates to asset_repo.get_all (not get_all_including_archived)
#[tokio::test]
async fn test_get_all_assets_excludes_archived() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all()
        .times(1)
        .return_once(|| Ok(vec![make_asset("active-id", false)]));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let result = svc.get_all_assets().await.unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id, "active-id");
}

// R19 — get_all_assets_with_archived delegates to asset_repo.get_all_including_archived
#[tokio::test]
async fn test_get_all_assets_with_archived_includes_both() {
    let active = make_asset("active-id", false);
    let archived = make_asset("archived-id", true);
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .times(1)
        .return_once(move || Ok(vec![active, archived]));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let all = svc.get_all_assets_with_archived().await.unwrap();
    assert!(all.iter().any(|a| a.id == "active-id"));
    assert!(all.iter().any(|a| a.id == "archived-id"));
}

// Category tests

// R1 — duplicate name, same case: service checks find_by_name before creating
#[tokio::test]
async fn test_create_category_rejects_duplicate_same_case() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_find_by_name().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "existing-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.create_category("Bonds").await.unwrap_err();
    assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
}

// R1 — duplicate name, different case: service checks find_by_name (case-insensitive lookup is the repo's concern)
#[tokio::test]
async fn test_create_category_rejects_duplicate_different_case() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_find_by_name().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "existing-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.create_category("bonds").await.unwrap_err();
    assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
}

// R2 — system category cannot be renamed (check moved into AssetCategory::update_from)
#[tokio::test]
async fn test_update_category_rejects_system_category() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            SYSTEM_CATEGORY_ID.to_string(),
            "uncategorized".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_category(SYSTEM_CATEGORY_ID, "Renamed")
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::SystemReadonly), "got: {err:?}");
}

// R1 — update with name already taken by a different category
#[tokio::test]
async fn test_update_category_rejects_duplicate_name() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat2-id".to_string(),
            "Stocks".to_string(),
        )))
    });
    cr.expect_find_by_name().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "other-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.update_category("cat2-id", "bonds").await.unwrap_err();
    assert!(matches!(err, AssetError::DuplicateName), "got: {err:?}");
}

// R2 — system category cannot be deleted (check moved into AssetCategory::ensure_deletable)
#[tokio::test]
async fn test_delete_category_rejects_system_category() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            SYSTEM_CATEGORY_ID.to_string(),
            "uncategorized".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.delete_category(SYSTEM_CATEGORY_ID).await.unwrap_err();
    assert!(matches!(err, AssetError::SystemProtected), "got: {err:?}");
}

// R3 — service calls reassign_assets_and_delete with the category id and system fallback
#[tokio::test]
async fn test_delete_category_reassigns_assets_to_default() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "bonds-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    cr.expect_reassign_assets_and_delete()
        .withf(|cat_id, fallback_id| cat_id == "bonds-id" && fallback_id == SYSTEM_CATEGORY_ID)
        .times(1)
        .return_once(|_, _| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    svc.delete_category("bonds-id").await.unwrap();
}

// MKT-043 — record_asset_price rejects unknown asset
#[tokio::test]
async fn test_record_asset_price_rejects_unknown_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("nonexistent-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::AssetNotFound { id }
                if id == "nonexistent-id"
        ),
        "got: {err:?}"
    );
}

// AST-006 — record_asset_price rejects archived asset
#[tokio::test]
async fn test_record_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("archived-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-103 — an agent's price is written with the source Agent, and the latest write
// wins: it is upserted whatever is at that date, never looked up first.
#[tokio::test]
async fn mkt_103_an_agents_price_is_upserted_with_the_source_agent() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date().never();
    pr.expect_upsert()
        .times(1)
        .withf(|price| {
            price.source == AssetPriceSource::Agent
                && price.date == "2019-12-31"
                && price.price == 512_300_000
        })
        .returning(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

    let recorded = svc
        .record_asset_price_by_agent("asset-id", "2019-12-31", 512_300_000)
        .await
        .expect("recorded");
    assert_eq!(
        (recorded.price, recorded.source),
        (512_300_000, AssetPriceSource::Agent)
    );
}

// MKT-103 — an agent's price goes through the rules of a price: an archived or unknown
// asset, a price that is not above zero and a future date are refused, and nothing is
// written.
#[tokio::test]
async fn mkt_103_an_agents_price_is_refused_like_any_price() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .withf(|id| id == "archived-id")
        .returning(|_| Ok(Some(make_asset("archived-id", true))));
    ar.expect_get_by_id()
        .withf(|id| id == "asset-id")
        .returning(|_| Ok(Some(make_asset("asset-id", false))));
    ar.expect_get_by_id().returning(|_| Ok(None));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().never();
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);

    let refused = |asset: &'static str, date: &'static str, price: i64| {
        let svc = &svc;
        async move {
            svc.record_asset_price_by_agent(asset, date, price)
                .await
                .expect_err("refused")
        }
    };
    assert!(matches!(
        refused("archived-id", "2019-12-31", 1_000_000).await,
        AssetError::Archived
    ));
    assert!(matches!(
        refused("unknown-id", "2019-12-31", 1_000_000).await,
        AssetError::AssetNotFound { .. }
    ));
    assert!(matches!(
        refused("asset-id", "2019-12-31", 0).await,
        AssetError::NotPositive
    ));
    assert!(matches!(
        refused("asset-id", "2999-01-01", 1_000_000).await,
        AssetError::DateInFuture
    ));
}

// CLI-029 — a price the owner typed on the command line is the owner's own: source
// Manual, replacing what was there (MKT-025).
#[tokio::test]
async fn cli_029_a_typed_price_in_micros_is_manual_and_replaces() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date().never();
    pr.expect_upsert()
        .times(1)
        .withf(|price| price.source == AssetPriceSource::Manual && price.price == 512_300_000)
        .returning(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let recorded = svc
        .record_asset_price_in_micros("asset-id", "2019-12-31", 512_300_000)
        .await
        .expect("recorded");
    assert_eq!(recorded.price, 512_300_000);
}

// MKT-021 — record_asset_price rejects price <= 0
#[tokio::test]
async fn test_record_asset_price_rejects_non_positive_price() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 0.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
}

// MKT-022 — record_asset_price rejects a future date
#[tokio::test]
async fn test_record_asset_price_rejects_future_date() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2099-12-31", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
}

// MKT-025, MKT-026 — record_asset_price calls upsert with correct micros and publishes event
#[tokio::test]
async fn test_record_asset_price_upserts_and_publishes_event_on_success() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .withf(|p| p.asset_id == "asset-id" && p.date == "2026-01-01" && p.price == 150_500_000)
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr).with_event_bus(bus);
    svc.record_asset_price("asset-id", "2026-01-01", 150.5)
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-057 — notify_asset_price_updated publishes AssetPriceUpdated when a bus is configured
#[tokio::test]
async fn notify_asset_price_updated_publishes_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(bus);
    svc.notify_asset_price_updated();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-031 — get_latest_price returns None when no price has been recorded
#[tokio::test]
async fn get_latest_price_returns_none_when_no_price_recorded() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_latest().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let result = svc.get_latest_price("asset-id").await.unwrap();
    assert!(result.is_none());
}

// MKT-031 — get_latest_price delegates to price_repo.get_latest and returns its result
#[tokio::test]
async fn get_latest_price_returns_latest_price_when_one_exists() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_latest()
        .times(1)
        .return_once(|_| Ok(Some(make_price("asset-id", "2026-01-03", 120_000_000))));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let latest = svc.get_latest_price("asset-id").await.unwrap().unwrap();
    assert_eq!(latest.date, "2026-01-03");
    assert_eq!(latest.price, 120_000_000);
}

// -------------------------------------------------------------------------
// get_asset_prices (MKT-072)
// -------------------------------------------------------------------------

// MKT-072 — get_asset_prices returns AssetNotFound for a nonexistent asset_id
#[tokio::test]
async fn test_get_asset_prices_rejects_unknown_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.get_asset_prices("nonexistent-id").await.unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::AssetNotFound { id }
                if id == "nonexistent-id"
        ),
        "got: {err:?}"
    );
}

// AST-006 — archive blocks mutations only; reads stay available.
#[tokio::test]
async fn test_get_asset_prices_succeeds_for_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Ok(vec![make_price("archived-id", "2026-01-01", 100_000_000)]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("archived-id").await.unwrap();
    assert_eq!(prices.len(), 1);
}

// MKT-072 — get_asset_prices returns an empty list when the asset exists but has no prices
#[tokio::test]
async fn test_get_asset_prices_returns_empty_list_when_no_prices() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Ok(vec![]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-id").await.unwrap();
    assert!(prices.is_empty());
}

// MKT-072 — get_asset_prices passes through whatever order price_repo returns
#[tokio::test]
async fn test_get_asset_prices_returns_all_records_sorted_date_descending() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().times(1).return_once(|_| {
        Ok(vec![
            make_price("asset-id", "2026-01-03", 130_000_000),
            make_price("asset-id", "2026-01-02", 120_000_000),
            make_price("asset-id", "2026-01-01", 100_000_000),
        ])
    });
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-id").await.unwrap();
    assert_eq!(prices.len(), 3);
    assert_eq!(prices[0].date, "2026-01-03");
    assert_eq!(prices[1].date, "2026-01-02");
    assert_eq!(prices[2].date, "2026-01-01");
    assert_eq!(prices[0].price, 130_000_000);
    assert_eq!(prices[1].price, 120_000_000);
    assert_eq!(prices[2].price, 100_000_000);
}

// MKT-072 — get_asset_prices calls price_repo with the requested asset_id
#[tokio::test]
async fn test_get_asset_prices_scoped_to_requested_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .withf(|id| id == "asset-a-id")
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-a-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .withf(|id| id == "asset-a-id")
        .times(1)
        .return_once(|_| Ok(vec![make_price("asset-a-id", "2026-01-01", 100_000_000)]));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let prices = svc.get_asset_prices("asset-a-id").await.unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].asset_id, "asset-a-id");
}

// -------------------------------------------------------------------------
// update_asset_price (MKT-082, MKT-083, MKT-084, MKT-085)
// -------------------------------------------------------------------------

// MKT-082 — validation runs before any repo call; no mock expectations needed
#[tokio::test]
async fn test_update_asset_price_rejects_non_positive_price() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 0.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NotPositive), "got: {err:?}");
}

// MKT-082 — non-finite check runs before micro conversion; no repo calls
#[tokio::test]
async fn test_update_asset_price_rejects_non_finite_price() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", f64::NAN)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::NonFinite), "got: {err:?}");
}

// MKT-082 — future new_date rejected by AssetPrice::new before DB lookup
#[tokio::test]
async fn test_update_asset_price_rejects_future_date() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2099-12-31", 150.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DateInFuture), "got: {err:?}");
}

// AST-006 — update_asset_price rejects archived asset
#[tokio::test]
async fn test_update_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("archived-id", "2026-01-01", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-083 — returns NotFound when get_by_asset_and_date returns None
#[tokio::test]
async fn test_update_asset_price_returns_not_found_for_missing_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(None));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::PriceNotFound { asset_id, date }
                if asset_id == "asset-id" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// MKT-083 — same original_date and new_date: service calls upsert (not replace_atomic)
#[tokio::test]
async fn test_update_asset_price_same_date_updates_price_in_place() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_upsert()
        .withf(|p| p.date == "2026-01-01" && p.price == 150_000_000)
        .times(1)
        .return_once(|_| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
        .await
        .unwrap();
}

// MKT-084 — different dates: service calls replace_atomic with original_date and new price
#[tokio::test]
async fn test_update_asset_price_date_change_deletes_old_and_upserts_new() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .withf(|id, orig, new_p| {
            id == "asset-id"
                && orig == "2026-01-01"
                && new_p.date == "2026-01-02"
                && new_p.price == 110_000_000
        })
        .times(1)
        .return_once(|_, _, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
        .await
        .unwrap();
}

// MKT-084 — date change always calls replace_atomic regardless of whether target date exists
#[tokio::test]
async fn test_update_asset_price_date_change_overwrites_existing_target_date() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .withf(|id, orig, new_p| {
            id == "asset-id"
                && orig == "2026-01-01"
                && new_p.date == "2026-01-02"
                && new_p.price == 200_000_000
        })
        .times(1)
        .return_once(|_, _, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-02", 200.0)
        .await
        .unwrap();
}

// MKT-085 — publishes AssetPriceUpdated after a successful update
#[tokio::test]
async fn test_update_asset_price_publishes_asset_price_updated_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_upsert().times(1).return_once(|_| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);
    svc.update_asset_price("asset-id", "2026-01-01", "2026-01-01", 150.0)
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// -------------------------------------------------------------------------
// delete_asset_price (MKT-090, MKT-091)
// -------------------------------------------------------------------------

// AST-006 — delete_asset_price rejects archived asset
#[tokio::test]
async fn test_delete_asset_price_rejects_archived_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("archived-id", true))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .delete_asset_price("archived-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::Archived), "got: {err:?}");
}

// MKT-090 — returns NotFound when get_by_asset_and_date returns None
#[tokio::test]
async fn delete_asset_price_returns_not_found_for_missing_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(None));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::PriceNotFound { asset_id, date }
                if asset_id == "asset-id" && date == "2026-01-01"
        ),
        "got: {err:?}"
    );
}

// MKT-090 — calls price_repo.delete with the correct (asset_id, date) after existence check
#[tokio::test]
async fn delete_asset_price_removes_the_record() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete()
        .withf(|id, date| id == "asset-id" && date == "2026-01-01")
        .times(1)
        .return_once(|_, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    svc.delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap();
}

// MKT-091 — publishes AssetPriceUpdated after a successful delete
#[tokio::test]
async fn delete_asset_price_publishes_asset_price_updated_event() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete().times(1).return_once(|_, _| Ok(()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);
    svc.delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap();
    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// -------------------------------------------------------------------------
// Asset price — infra-translation coverage (gold rule)
// -------------------------------------------------------------------------

fn db_err() -> anyhow::Error {
    anyhow::anyhow!("simulated database failure")
}

// record_asset_price translates raw asset_repo failure → DatabaseError on the asset leaf
#[tokio::test]
async fn record_asset_price_translates_asset_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Err(db_err()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 100.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// record_asset_price translates raw price_repo upsert failure → DatabaseError on the price leaf
#[tokio::test]
async fn record_asset_price_translates_price_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().times(1).return_once(|_| Err(db_err()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let err = svc
        .record_asset_price("asset-id", "2026-01-01", 150.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// get_asset_prices translates raw price_repo get_all failure → DatabaseError
#[tokio::test]
async fn get_asset_prices_translates_price_repo_failure_to_database_error() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .times(1)
        .return_once(|_| Ok(Some(make_asset("asset-id", false))));
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .times(1)
        .return_once(|_| Err(db_err()));
    let svc = make_svc(ar, MockAssetCategoryRepository::new(), pr);
    let err = svc.get_asset_prices("asset-id").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// update_asset_price (different dates) translates raw replace_atomic failure → DatabaseError
#[tokio::test]
async fn update_asset_price_translates_replace_atomic_failure_to_database_error() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_replace_atomic()
        .times(1)
        .return_once(|_, _, _| Err(db_err()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "2026-01-02", 110.0)
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// delete_asset_price translates raw price_repo delete failure → DatabaseError
#[tokio::test]
async fn delete_asset_price_translates_repo_failure_to_database_error() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_by_asset_and_date()
        .times(1)
        .return_once(|_, _| Ok(Some(make_price("asset-id", "2026-01-01", 100_000_000))));
    pr.expect_delete()
        .times(1)
        .return_once(|_, _| Err(db_err()));
    let svc = make_svc(
        ar_with_writable_asset("asset-id"),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .delete_asset_price("asset-id", "2026-01-01")
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// update_asset_price surfaces InvalidDateFormat for a malformed new_date,
// echoing the offending input on the wire (boyscout: previously surfaced as opaque Unknown).
#[tokio::test]
async fn update_asset_price_surfaces_invalid_date_format() {
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_asset_price("asset-id", "2026-01-01", "not-a-date", 100.0)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::InvalidDateFormat { date }
                if date == "not-a-date"
        ),
        "got: {err:?}"
    );
}

// ── Mock-based unit tests for event bus branches and error paths ──────────

#[tokio::test]
async fn update_asset_returns_archived_error() {
    let archived_asset = make_asset("a-id", true);
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(move |_| Ok(Some(archived_asset)));
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

    let err = svc
        .update_asset(UpdateAssetDTO {
            kind: None,
            asset_id: "a-id".to_string(),
            name: "New".to_string(),
            reference: "REF".to_string(),
            isin: None,
            class: AssetClass::Cash,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap_err();

    assert!(
        matches!(&err, AssetError::Archived),
        "expected Archived, got: {err}"
    );
}

#[tokio::test]
async fn update_asset_returns_category_not_found() {
    let active_asset = make_asset("a-id", false);
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(move |_| Ok(Some(active_asset)));
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().return_once(|_| Ok(None));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

    let err = svc
        .update_asset(UpdateAssetDTO {
            kind: None,
            asset_id: "a-id".to_string(),
            name: "New".to_string(),
            reference: "REF".to_string(),
            isin: None,
            class: AssetClass::Cash,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: "missing-cat".to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap_err();

    assert!(
        matches!(&err, AssetError::CategoryNotFound { .. }),
        "expected AssetError::CategoryNotFound, got: {err:?}"
    );
}

#[tokio::test]
async fn test_archive_asset_emits_event_when_bus_present() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("a-id", false))));
    ar.expect_archive().times(1).return_once(|_| Ok(()));
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.archive_asset("a-id").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::AssetUpdated);
}

#[tokio::test]
async fn test_unarchive_asset_emits_event_when_bus_present() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("a-id", true))));
    ar.expect_unarchive().times(1).return_once(|_| Ok(()));
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.unarchive_asset("a-id").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::AssetUpdated);
}

#[tokio::test]
async fn test_delete_asset_emits_event_when_bus_present() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("a-id", false))));
    ar.expect_delete().times(1).return_once(|_| Ok(()));
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.delete_asset("a-id").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::AssetUpdated);
}

// CSH-016 — update_asset rejects a system Cash Asset
#[tokio::test]
async fn test_update_asset_rejects_cash_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .return_once(|_| Ok(Some(make_category())));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

    let err = svc
        .update_asset(UpdateAssetDTO {
            kind: None,
            asset_id: "system-cash-USD".to_string(),
            name: "Renamed".to_string(),
            reference: "USD".to_string(),
            isin: None,
            class: AssetClass::Cash,
            currency: "USD".to_string(),
            risk_level: 1,
            category_id: SYSTEM_CATEGORY_ID.to_string(),
            exchange: None,
            interest_bearing: false,
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&err, AssetError::CashAssetNotEditable),
        "got: {err}"
    );
}

// CSH-016 — archive_asset rejects a system Cash Asset
#[tokio::test]
async fn test_archive_asset_rejects_cash_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let err = svc.archive_asset("system-cash-USD").await.unwrap_err();
    assert!(
        matches!(&err, AssetError::CashAssetNotEditable),
        "got: {err}"
    );
}

// CSH-016 — unarchive_asset rejects a system Cash Asset
#[tokio::test]
async fn test_unarchive_asset_rejects_cash_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let err = svc.unarchive_asset("system-cash-USD").await.unwrap_err();
    assert!(
        matches!(&err, AssetError::CashAssetNotEditable),
        "got: {err}"
    );
}

// CSH-016 — delete_asset rejects a system Cash Asset
#[tokio::test]
async fn test_delete_asset_rejects_cash_asset() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_cash_asset("system-cash-USD"))));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let err = svc.delete_asset("system-cash-USD").await.unwrap_err();
    assert!(
        matches!(&err, AssetError::CashAssetNotEditable),
        "got: {err}"
    );
}

// CSH-016 — archive_asset surfaces NotFound when the id is unknown
#[tokio::test]
async fn test_archive_asset_returns_not_found_for_unknown_id() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );

    let err = svc.archive_asset("missing").await.unwrap_err();
    assert!(
        matches!(&err, AssetError::AssetNotFound { .. }),
        "got: {err}"
    );
}

#[tokio::test]
async fn test_create_category_emits_event_when_bus_present() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_find_by_name().times(1).return_once(|_| Ok(None));
    cr.expect_create().times(1).return_once(Ok);
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.create_category("NewCat").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::CategoryUpdated);
}

#[tokio::test]
async fn test_update_category_emits_event_when_bus_present() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "some-id".to_string(),
            "Old".to_string(),
        )))
    });
    cr.expect_find_by_name().times(1).return_once(|_| Ok(None));
    cr.expect_update().times(1).return_once(Ok);
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.update_category("some-id", "Updated").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::CategoryUpdated);
}

#[tokio::test]
async fn test_delete_category_emits_event_when_bus_present() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    cr.expect_reassign_assets_and_delete()
        .times(1)
        .return_once(|_, _| Ok(()));
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    )
    .with_event_bus(Arc::clone(&bus));

    svc.delete_category("some-cat-id").await.unwrap();

    let event = rx.drain().pop().expect("the event fired");
    assert_eq!(event, Event::CategoryUpdated);
}

// -------------------------------------------------------------------------
// Category CRUD typed-error coverage (PR 6 — first PR enforcing the new
// gold infra-translation rule: per-BC `*ApplicationError::DatabaseError`
// with no `hint` payload; full diagnostic preserved server-side via
// `tracing::error!` only.)
// -------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
#[error("simulated DB failure")]
struct SimulatedDbError;

// PR 6 — create_category surfaces find_by_name repo failure as
// AssetError::DatabaseError (no payload — diagnostic stays
// in tracing). Exercises the typed-error contract for the uniqueness
// pre-check failure path.
#[tokio::test]
async fn test_create_category_returns_database_error_when_find_by_name_fails() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_find_by_name()
        .times(1)
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.create_category("anything").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// PR 6 — update_category surfaces get_by_id Ok(None) as a typed
// application-class NotFound carrying the requested ID. Distinct from the
// get_by_id Err path (which becomes DatabaseError).
#[tokio::test]
async fn test_update_category_returns_not_found_when_aggregate_missing() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| Ok(None));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc
        .update_category("missing-id", "Anything")
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::CategoryNotFound { id }
                if id == "missing-id"
        ),
        "got: {err:?}"
    );
}

// PR 6 — delete_category surfaces reassign_assets_and_delete repo failure
// as DatabaseError. Distinct from the get_by_id Ok(None) path (NotFound)
// and the ensure_deletable path (Validation::SystemProtected).
#[tokio::test]
async fn test_delete_category_returns_database_error_when_reassign_fails() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().times(1).return_once(|_| {
        Ok(Some(AssetCategory::from_storage(
            "some-id".to_string(),
            "Bonds".to_string(),
        )))
    });
    cr.expect_reassign_assets_and_delete()
        .times(1)
        .return_once(|_, _| Err(SimulatedDbError.into()));
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );
    let err = svc.delete_category("some-id").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// Asset CRUD typed-error coverage (PR 7)
// -------------------------------------------------------------------------

// create_asset surfaces asset_repo.create failure as DatabaseError after
// category lookup succeeds. Distinct path from the category-side
// DatabaseError covered above.
#[tokio::test]
async fn test_create_asset_returns_database_error_when_repo_create_fails() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id()
        .return_once(|_| Ok(Some(make_category())));
    let mut ar = MockAssetRepository::new();
    ar.expect_get_all_including_archived()
        .returning(|| Ok(vec![]));
    ar.expect_create()
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());
    let err = svc.create_asset(base_dto("Bond")).await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// load_asset_for_crud surfaces Ok(None) as typed NotFound carrying the ID.
// Exercised through archive_asset (the simplest write that hits the helper).
#[tokio::test]
async fn test_archive_asset_returns_not_found_with_id() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().return_once(|_| Ok(None));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.archive_asset("missing-id").await.unwrap_err();
    assert!(
        matches!(
            &err,
            AssetError::AssetNotFound { id }
                if id == "missing-id"
        ),
        "got: {err:?}"
    );
}

// delete_asset surfaces asset_repo.delete failure as DatabaseError after
// the ensure_user_managed invariant passes.
#[tokio::test]
async fn test_delete_asset_returns_database_error_when_repo_delete_fails() {
    let asset = make_asset("some-id", false);
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id().return_once(move |_| Ok(Some(asset)));
    ar.expect_delete()
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.delete_asset("some-id").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// load_asset_for_crud surfaces a get_by_id repo error (distinct from
// Ok(None) → NotFound) as DatabaseError. Exercised through archive_asset
// (the simplest write that hits the helper).
#[tokio::test]
async fn test_archive_asset_returns_database_error_when_load_fails() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(
        ar,
        MockAssetCategoryRepository::new(),
        MockAssetPriceRepository::new(),
    );
    let err = svc.archive_asset("some-id").await.unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// -------------------------------------------------------------------------
// record_daily_closes (SPF-030/031/032/034)
// -------------------------------------------------------------------------

// SPF-034 — each DatedClose is upserted with source=YahooFinance; the
// returned count matches the number of entries written.
#[tokio::test]
async fn record_daily_closes_upserts_each_entry_with_yahoo_finance_source() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .withf(|p| {
            p.asset_id == "asset-id"
                && p.source == AssetPriceSource::YahooFinance
                && (p.date == "2026-06-08" || p.date == "2026-06-09")
        })
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let count = svc
        .record_daily_closes(
            "asset-id",
            vec![
                DatedClose {
                    date: "2026-06-08".to_string(),
                    price: 290_000_000,
                },
                DatedClose {
                    date: "2026-06-09".to_string(),
                    price: 291_000_000,
                },
            ],
        )
        .await
        .unwrap();
    assert_eq!(count, 2, "SPF-050 relies on this count for updated_count");
}

// MKT-021 — a close past the largest amount is skipped, not stored, by
// the daily closes and by the backfill; the others are written.
#[tokio::test]
async fn a_close_past_the_limit_is_skipped() {
    use crate::shared::domain::amount::LARGEST_AMOUNT;
    let closes = || {
        vec![
            DatedClose {
                date: "2026-06-08".to_string(),
                price: LARGEST_AMOUNT + 1,
            },
            DatedClose {
                date: "2026-06-09".to_string(),
                price: LARGEST_AMOUNT,
            },
        ]
    };
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
    pr.expect_upsert()
        .withf(|p| p.date == "2026-06-09" && p.price == LARGEST_AMOUNT)
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let daily = svc.record_daily_closes("asset-id", closes()).await;
    let filled = svc.record_missing_daily_closes("asset-id", closes()).await;

    assert_eq!(daily.expect("the daily closes"), 1);
    assert_eq!(filled.expect("the backfill").written, 1);
}

// SPF-032 — an empty series (all days absent — non-trading days) writes
// nothing and returns Ok(0); this is not a skip or an error.
#[tokio::test]
async fn record_daily_closes_with_empty_series_writes_nothing() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let count = svc.record_daily_closes("asset-id", vec![]).await.unwrap();
    assert_eq!(count, 0);
}

// A per-write repository failure surfaces as the typed DatabaseError.
#[tokio::test]
async fn record_daily_closes_surfaces_database_error_on_upsert_failure() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_upsert()
        .return_once(|_| Err(SimulatedDbError.into()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );
    let err = svc
        .record_daily_closes(
            "asset-id",
            vec![DatedClose {
                date: "2026-06-08".to_string(),
                price: 290_000_000,
            }],
        )
        .await
        .unwrap_err();
    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

fn backfill_close(date: &str) -> DatedClose {
    DatedClose {
        date: date.to_string(),
        price: 100_000_000,
    }
}

// MKT-192/194 — only the dates with no recorded price are written, whatever the
// recorded price's source; the others are counted as skipped.
#[tokio::test]
async fn record_missing_daily_closes_writes_only_the_dates_without_a_price() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().times(1).return_once(|_| {
        Ok(vec![AssetPrice::restore(
            "asset-id".to_string(),
            "2026-06-09".to_string(),
            50_000_000,
            AssetPriceSource::Manual,
        )])
    });
    pr.expect_upsert()
        .withf(|p| {
            p.asset_id == "asset-id"
                && p.source == AssetPriceSource::YahooFinance
                && (p.date == "2026-06-08" || p.date == "2026-06-10")
        })
        .times(2)
        .returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let fill = svc
        .record_missing_daily_closes(
            "asset-id",
            vec![
                backfill_close("2026-06-08"),
                backfill_close("2026-06-09"),
                backfill_close("2026-06-10"),
            ],
        )
        .await
        .unwrap();

    assert_eq!(
        fill,
        PriceHistoryBackfillOutcome {
            written: 2,
            already_priced: 1
        }
    );
}

// MKT-194 — a backfill that wrote at least one close publishes AssetPriceUpdated.
#[tokio::test]
async fn record_missing_daily_closes_publishes_when_a_close_was_written() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| Ok(vec![]));
    pr.expect_upsert().times(1).returning(|_| Ok(()));
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);

    svc.record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap();

    let event = rx.drain().pop().expect("event not received within 200ms");
    assert_eq!(event, Event::AssetPriceUpdated);
}

// MKT-194 — a backfill that wrote nothing publishes nothing. The test above
// proves the same bus wiring does deliver the event when a close is written.
#[tokio::test]
async fn record_missing_daily_closes_publishes_nothing_when_every_date_had_a_price() {
    let bus = Arc::new(SideEffectEventBus::new());
    let mut rx = bus.subscribe();
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset().return_once(|_| {
        Ok(vec![AssetPrice::restore(
            "asset-id".to_string(),
            "2026-06-08".to_string(),
            50_000_000,
            AssetPriceSource::YahooFinance,
        )])
    });
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    )
    .with_event_bus(bus);

    let fill = svc
        .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap();

    assert_eq!(
        fill,
        PriceHistoryBackfillOutcome {
            written: 0,
            already_priced: 1
        }
    );
    assert!(
        rx.drain().is_empty(),
        "no event may be published when nothing was written"
    );
}

// A price listing failure surfaces as DatabaseError before any write.
#[tokio::test]
async fn record_missing_daily_closes_surfaces_a_listing_failure() {
    let mut pr = MockAssetPriceRepository::new();
    pr.expect_get_all_for_asset()
        .return_once(|_| Err(SimulatedDbError.into()));
    pr.expect_upsert().times(0);
    let svc = make_svc(
        MockAssetRepository::new(),
        MockAssetCategoryRepository::new(),
        pr,
    );

    let err = svc
        .record_missing_daily_closes("asset-id", vec![backfill_close("2026-06-08")])
        .await
        .unwrap_err();

    assert!(matches!(err, AssetError::DatabaseError), "got: {err:?}");
}

// No rule — a stored label that already clashes is accepted unchanged.
#[tokio::test]
async fn update_category_accepts_the_unchanged_label_even_when_it_already_clashes() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().returning(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat-1".to_string(),
            "Tech".to_string(),
        )))
    });
    cr.expect_find_by_name().returning(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat-clash".to_string(),
            "Tech".to_string(),
        )))
    });
    cr.expect_update().returning(Ok);
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );

    let result = svc.update_category("cat-1", "Tech").await;
    assert!(
        result.is_ok(),
        "the unchanged label must be accepted despite the clash, got {result:?}"
    );
}

// CAT-001 — changing the label TO one another category already holds is still
// rejected: the guard binds the label being set.
#[tokio::test]
async fn update_category_still_rejects_changing_the_label_to_one_another_category_holds() {
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().returning(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat-1".to_string(),
            "Old Label".to_string(),
        )))
    });
    cr.expect_find_by_name().returning(|_| {
        Ok(Some(AssetCategory::from_storage(
            "cat-2".to_string(),
            "Growth".to_string(),
        )))
    });
    let svc = make_svc(
        MockAssetRepository::new(),
        cr,
        MockAssetPriceRepository::new(),
    );

    let result = svc.update_category("cat-1", "Growth").await;
    assert!(matches!(result, Err(AssetError::DuplicateName)));
}
