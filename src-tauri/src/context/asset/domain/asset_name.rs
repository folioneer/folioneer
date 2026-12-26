//! CLI-011 — the asset a person names by what they typed.

use super::asset::Asset;
use crate::shared::domain::name::same_name;

/// CLI-011 — whether `typed` names this asset: its name, its reference, its ISIN, or its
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

/// Why an asset named by what a person typed was not found (CLI-011).
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum AssetNameError {
    /// No asset but a Cash Asset has this name or reference.
    #[error("no asset matches {typed}")]
    NotFound {
        /// What the person typed.
        typed: String,
    },
    /// More than one asset has this name or reference.
    #[error("more than one asset matches {typed}")]
    Ambiguous {
        /// What the person typed.
        typed: String,
    },
}

/// CLI-011 — the one asset `typed` names, among assets that are not cash (CSH-018, TRX-064).
pub fn asset_named<'a>(assets: &'a [Asset], typed: &str) -> Result<&'a Asset, AssetNameError> {
    let mut matches = assets
        .iter()
        .filter(|asset| !asset.is_cash() && names_asset(asset, typed));
    let asset = matches.next().ok_or_else(|| AssetNameError::NotFound {
        typed: typed.to_string(),
    })?;
    if matches.next().is_some() {
        return Err(AssetNameError::Ambiguous {
            typed: typed.to_string(),
        });
    }
    Ok(asset)
}

#[cfg(test)]
#[path = "asset_name_tests.rs"]
mod tests;
