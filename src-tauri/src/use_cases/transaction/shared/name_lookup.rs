//! The account and the asset a person named by what they typed (CLI-011): each recording by
//! name finds them so.

use crate::context::account::{Account, AccountServiceContract};
use crate::context::asset::{Asset, AssetServiceContract};
use crate::core::logger::BACKEND;

/// Why an account or an asset named by what a user typed was not found (CLI-011).
#[derive(Debug, thiserror::Error, serde::Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum NameLookupError {
    /// No account has this name.
    #[error("no account named {typed}")]
    AccountNotFound {
        /// What the user typed.
        typed: String,
    },
    /// More than one account has this name.
    #[error("more than one account named {typed}")]
    AccountAmbiguous {
        /// What the user typed.
        typed: String,
    },
    /// No asset but a Cash Asset has this name or reference.
    #[error("no asset matches {typed}")]
    AssetNotFound {
        /// What the user typed.
        typed: String,
    },
    /// More than one asset has this name or reference.
    #[error("more than one asset matches {typed}")]
    AssetAmbiguous {
        /// What the user typed.
        typed: String,
    },
    /// The accounts or assets could not be read.
    #[error("database error")]
    DatabaseError,
}

/// The account and asset a user named by what they typed (CLI-011).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedTarget {
    /// The account's id.
    pub account_id: String,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The asset's id.
    pub asset_id: String,
    /// The asset's reference.
    pub asset_reference: String,
}

/// Case ignored for every letter, not only ASCII ("épargne" finds "Épargne").
fn same_words(stored: &str, typed: &str) -> bool {
    stored.to_lowercase() == typed.to_lowercase()
}

/// CLI-011 — the one account with this name.
fn match_account<'a>(accounts: &'a [Account], typed: &str) -> Result<&'a Account, NameLookupError> {
    let mut matches = accounts
        .iter()
        .filter(|account| same_words(&account.name, typed));
    let account = matches
        .next()
        .ok_or_else(|| NameLookupError::AccountNotFound {
            typed: typed.to_string(),
        })?;
    if matches.next().is_some() {
        return Err(NameLookupError::AccountAmbiguous {
            typed: typed.to_string(),
        });
    }
    Ok(account)
}

/// CLI-011 — whether `typed` names this asset: its name, its reference, its ISIN, or its
/// reference with the code of its exchange (`ASML@XAMS`).
fn names_asset(asset: &Asset, typed: &str) -> bool {
    same_words(&asset.name, typed)
        || same_words(&asset.reference, typed)
        || asset
            .isin
            .as_deref()
            .is_some_and(|isin| same_words(isin, typed))
        || typed.rsplit_once('@').is_some_and(|(reference, code)| {
            same_words(&asset.reference, reference)
                && asset
                    .exchange
                    .as_ref()
                    .is_some_and(|exchange| same_words(&exchange.code, code))
        })
}

/// CLI-011 — the one asset `typed` names, among assets that are not cash.
fn match_asset<'a>(assets: &'a [Asset], typed: &str) -> Result<&'a Asset, NameLookupError> {
    let mut matches = assets
        .iter()
        .filter(|asset| !asset.is_cash() && names_asset(asset, typed));
    let asset = matches
        .next()
        .ok_or_else(|| NameLookupError::AssetNotFound {
            typed: typed.to_string(),
        })?;
    if matches.next().is_some() {
        return Err(NameLookupError::AssetAmbiguous {
            typed: typed.to_string(),
        });
    }
    Ok(asset)
}

/// CLI-011 — the one account with this name and the one asset with this name or
/// reference, case ignored for every letter; a Cash Asset is never matched (CSH-018,
/// TRX-064). Nothing is written.
pub async fn find_by_name(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    account: &str,
    asset: &str,
) -> Result<NamedTarget, NameLookupError> {
    let accounts = account_service.accounts_in_use().await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "find_by_name: account lookup failed");
        NameLookupError::DatabaseError
    })?;
    let assets = asset_service.get_non_cash_assets().await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "find_by_name: asset lookup failed");
        NameLookupError::DatabaseError
    })?;
    let account = match_account(&accounts, account)?;
    let asset = match_asset(&assets, asset)?;
    Ok(NamedTarget {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        currency: account.currency.clone(),
        asset_id: asset.id.clone(),
        asset_reference: asset.reference.clone(),
    })
}

/// CLI-011 — the one asset `typed` names, for a recording that names no account.
pub async fn find_asset_by_name(
    asset_service: &dyn AssetServiceContract,
    typed: &str,
) -> Result<Asset, NameLookupError> {
    let assets = asset_service.get_non_cash_assets().await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "find_asset_by_name: asset lookup failed");
        NameLookupError::DatabaseError
    })?;
    match_asset(&assets, typed).cloned()
}

/// CLI-011 — the one account with this name, for a recording that names no asset.
pub async fn find_account_by_name(
    account_service: &dyn AccountServiceContract,
    typed: &str,
) -> Result<Account, NameLookupError> {
    let accounts = account_service.accounts_in_use().await.map_err(|error| {
        tracing::error!(target: BACKEND, err = ?error, "find_account_by_name: account lookup failed");
        NameLookupError::DatabaseError
    })?;
    match_account(&accounts, typed).cloned()
}

#[cfg(test)]
#[path = "name_lookup_tests.rs"]
mod tests;
