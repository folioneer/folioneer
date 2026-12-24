//! What a dividend and free shares both check of the asset they name (DIV-011, FSD-011).

use super::holds;
use crate::context::account::{Account, AccountError, AccountService};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::core::logger::BACKEND;
use jiff::civil::Date;

/// Why an asset a dividend or free shares name is refused (DIV-011, FSD-011).
pub enum HeldAsset {
    /// The account is not found, or the portfolio cannot be read.
    Refused(AccountError),
    /// No asset has this id.
    NotFound,
    /// The asset is the cash line.
    Cash,
    /// The account does not hold it today.
    NotHeld,
}

/// DIV-011 / FSD-011 — what a dividend and free shares both check: the account exists,
/// the asset exists, is not the cash line and is held — on `held_on` or before it when
/// given (a dividend's date), today otherwise. The account and the asset's currency are
/// returned.
pub async fn ensure_held_asset(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
    held_on: Option<Date>,
) -> Result<(Account, String), HeldAsset> {
    let account = account_service
        .get_by_id(account_id)
        .await
        .map_err(HeldAsset::Refused)?
        .ok_or_else(|| {
            HeldAsset::Refused(AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })
        })?;
    let asset = asset_service
        .get_asset_by_id(asset_id)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "held asset: get_asset_by_id failed");
            HeldAsset::Refused(AccountError::DatabaseError)
        })?;
    let asset_currency = match asset {
        None => return Err(HeldAsset::NotFound),
        Some(a) if a.class == AssetClass::Cash => return Err(HeldAsset::Cash),
        Some(a) => a.currency,
    };
    let held = match held_on {
        Some(date) => {
            // DIV-011 — a dividend is paid after the date that gave the right to it, so a
            // position sold since still receives it.
            account_service
                .held_on_or_before(account_id, asset_id, date)
                .await
        }
        None => holds(account_service, account_id, asset_id).await,
    };
    if !held.map_err(HeldAsset::Refused)? {
        return Err(HeldAsset::NotHeld);
    }
    Ok((account, asset_currency))
}
