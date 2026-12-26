use super::*;
use crate::context::asset::{AssetCategory, AssetClass, AssetKind, Exchange};

fn asset(id: &str, name: &str, reference: &str, exchange: Option<&str>) -> Asset {
    Asset::restore(
        id.to_string(),
        AssetKind::Custom,
        name.to_string(),
        AssetClass::Stocks,
        AssetCategory::default(),
        "EUR".to_string(),
        3,
        reference.to_string(),
        (id == "a1").then(|| "NL0010273215".to_string()),
        false,
        exchange.map(|code| Exchange {
            code: code.to_string(),
            label: code.to_string(),
        }),
        false,
        false,
    )
}

fn cash() -> Asset {
    Asset::restore(
        "cash".to_string(),
        AssetKind::Cash,
        "Euro".to_string(),
        AssetClass::Cash,
        AssetCategory::default(),
        "EUR".to_string(),
        1,
        "EUR".to_string(),
        None,
        false,
        None,
        false,
        false,
    )
}

// CLI-011 — an asset is named by its name, its reference, its ISIN or its reference with its
// exchange, the case ignored.
#[test]
fn cli_011_an_asset_is_named_four_ways() {
    let assets = [
        asset("a1", "Énergie", "ASML", Some("XAMS")),
        asset("a2", "Other", "OTH", None),
    ];

    for typed in ["énergie", "asml", "nl0010273215", "asml@xams"] {
        let found = asset_named(&assets, typed).map(|found| found.id.as_str());
        assert_eq!(found, Ok("a1"), "{typed}");
    }
}

// CLI-011 — a reference two assets share is ambiguous; its exchange tells them apart.
#[test]
fn cli_011_a_shared_reference_is_ambiguous_without_its_exchange() {
    let assets = [
        asset("a1", "One", "ASML", Some("XAMS")),
        asset("a2", "Two", "ASML", Some("XNAS")),
    ];

    assert_eq!(
        asset_named(&assets, "ASML").map(|found| found.id.as_str()),
        Err(AssetNameError::Ambiguous {
            typed: "ASML".to_string()
        })
    );
    assert_eq!(
        asset_named(&assets, "ASML@XNAS").map(|found| found.id.as_str()),
        Ok("a2")
    );
}

// CLI-011, CSH-018 — a Cash Asset is never matched.
#[test]
fn cli_011_a_cash_asset_is_not_found() {
    assert_eq!(
        asset_named(&[cash()], "EUR").map(|found| found.id.as_str()),
        Err(AssetNameError::NotFound {
            typed: "EUR".to_string()
        })
    );
}
