//! AGT-044A — the asset a person names by what they typed.

use super::asset::Asset;
use crate::context::asset::error::AssetError;
use crate::shared::domain::name::same_name;

/// AGT-044A — whether `typed` names this asset: its name, its reference, its ISIN, or its
/// reference with the code of its exchange (`ASML@XAMS`).
fn names_asset(asset: &Asset, typed: &str) -> bool {
    same_name(&asset.name, typed)
        || same_name(&asset.reference, typed)
        || asset
            .isin
            .as_deref()
            .is_some_and(|isin| same_name(isin, typed))
        || typed.rsplit_once('@').is_some_and(|(reference, code)| {
            same_name(&asset.reference, reference)
                && asset
                    .exchange
                    .as_ref()
                    .is_some_and(|exchange| same_name(&exchange.code, code))
        })
}

/// AGT-044A — the one asset `typed` names, among assets that are not cash (CSH-018, TRX-064).
pub fn asset_named<'a>(assets: &'a [Asset], typed: &str) -> Result<&'a Asset, AssetError> {
    let mut matches = assets
        .iter()
        .filter(|asset| !asset.is_cash() && names_asset(asset, typed));
    let asset = matches.next().ok_or_else(|| AssetError::NameNotFound {
        typed: typed.to_string(),
    })?;
    if matches.next().is_some() {
        return Err(AssetError::NameAmbiguous {
            typed: typed.to_string(),
        });
    }
    Ok(asset)
}

#[cfg(test)]
#[path = "asset_name_tests.rs"]
mod tests;
