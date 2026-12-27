use super::*;
use crate::context::asset::{
    AssetClass, AssetError, CreateAssetDTO, MockAssetCategoryRepository, MockAssetPriceRepository,
    MockAssetRepository,
};
use std::sync::Arc;

pub(super) fn make_svc(
    ar: MockAssetRepository,
    cr: MockAssetCategoryRepository,
    pr: MockAssetPriceRepository,
) -> AssetService {
    AssetService::new(Box::new(ar), Box::new(cr), Box::new(pr))
}

pub(super) fn make_asset(id: &str, archived: bool) -> Asset {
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

    let refused = svc().update_asset(edit("XAMS"), false).await.unwrap_err();
    assert!(matches!(
        refused,
        AssetError::AssetAlreadyExists { existing_id, .. } if existing_id == "other"
    ));

    let kept = svc()
        .update_asset(edit("XNAS"), false)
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
        .update_asset(
            UpdateAssetDTO {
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
            },
            false,
        )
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

pub(super) fn db_err() -> anyhow::Error {
    anyhow::anyhow!("simulated database failure")
}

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
        .update_asset(
            UpdateAssetDTO {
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
            },
            false,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(&err, AssetError::Archived),
        "expected Archived, got: {err}"
    );
}

// AST-042 — the currency's refusal comes before any other of the edit: the category is not
// looked up, and nothing is written.
#[tokio::test]
async fn ast_042_another_currency_is_refused_before_any_other_check() {
    let mut ar = MockAssetRepository::new();
    ar.expect_get_by_id()
        .return_once(|_| Ok(Some(make_asset("a-id", false))));
    ar.expect_update().never();
    let mut cr = MockAssetCategoryRepository::new();
    cr.expect_get_by_id().never();
    let svc = make_svc(ar, cr, MockAssetPriceRepository::new());

    let refused = svc
        .update_asset(
            UpdateAssetDTO {
                kind: None,
                asset_id: "a-id".to_string(),
                name: String::new(),
                reference: "REF".to_string(),
                isin: None,
                class: AssetClass::Stocks,
                currency: "CHF".to_string(),
                risk_level: 1,
                category_id: "missing".to_string(),
                exchange: None,
                interest_bearing: false,
            },
            true,
        )
        .await;

    assert!(
        matches!(refused, Err(AssetError::CurrencyNotEditable)),
        "{refused:?}"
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
        .update_asset(
            UpdateAssetDTO {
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
            },
            false,
        )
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
        .update_asset(
            UpdateAssetDTO {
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
            },
            false,
        )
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
pub(super) struct SimulatedDbError;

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

// CAT-001 — a stored label that already clashes is accepted unchanged: two labels an accented
// capital alone told apart could be stored before the comparison folded it.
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
