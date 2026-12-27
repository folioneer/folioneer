//! What a sale and a Fraction both check of the asset they take out (SEL-037).

use crate::context::account::{AccountError, AccountService};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;

/// SEL-037 — an archived asset is not sold: it is unarchived first (AST-018). An asset that
/// does not exist is left to the recording's own refusal.
pub(crate) async fn ensure_sellable(
    account_service: &AccountService,
    asset_service: &dyn AssetServiceContract,
    account_id: &str,
    asset_id: &str,
) -> Result<(), AccountError> {
    account_service.ensure_not_archived(account_id).await?;
    let asset = asset_service
        .get_asset_by_id(asset_id)
        .await
        .map_err(|e| {
            tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "sellable asset: get_asset_by_id failed");
            AccountError::DatabaseError
        })?;
    if asset.is_some_and(|asset| asset.is_archived) {
        return Err(AccountError::ArchivedAssetSell);
    }
    Ok(())
}
