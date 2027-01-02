//! The account and the asset a person named by what they typed (AGT-044A): each recording by
//! name finds them so.

use crate::context::account::{Account, AccountService};
use crate::context::asset::{asset_named, AssetError, AssetServiceContract};
use crate::core::logger::BACKEND;
use crate::shared::domain::name::same_name;

/// Why an account or an asset named by what a user typed was not found (AGT-044B).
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

impl NameLookupError {
    /// AGT-044B — why `asset_named` found no one asset. It refuses by the name alone; any other
    /// rejection is told in the log and read as a portfolio that cannot be read.
    pub fn of_asset(error: &AssetError) -> Self {
        match error {
            AssetError::NameNotFound { typed } => Self::AssetNotFound {
                typed: typed.clone(),
            },
            AssetError::NameAmbiguous { typed } => Self::AssetAmbiguous {
                typed: typed.clone(),
            },
            other => {
                tracing::error!(target: BACKEND, err = ?other, "an asset lookup refused by no name");
                Self::DatabaseError
            }
        }
    }
}

/// The account and asset a user named by what they typed (AGT-044A).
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

/// AGT-044A — the one account with this name.
fn match_account<'a>(accounts: &'a [Account], typed: &str) -> Result<&'a Account, NameLookupError> {
    let mut matches = accounts
        .iter()
        .filter(|account| same_name(&account.name, typed));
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

/// AGT-044A — the one account with this name and the one asset with this name or
/// reference, case ignored for every letter; a Cash Asset is never matched (CSH-018,
/// TRX-064). Nothing is written.
pub async fn find_by_name(
    account_service: &AccountService,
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
    let asset = asset_named(&assets, asset).map_err(|error| NameLookupError::of_asset(&error))?;
    Ok(NamedTarget {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        currency: account.currency.clone(),
        asset_id: asset.id.clone(),
        asset_reference: asset.reference.clone(),
    })
}

/// AGT-044A — the one account with this name, for a recording that names no asset.
pub async fn find_account_by_name(
    account_service: &AccountService,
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
