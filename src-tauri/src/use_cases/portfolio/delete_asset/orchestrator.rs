use super::error::{DeleteAssetError, DeleteAssetTask};
use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Guards and delegates asset hard-deletion across the asset and account bounded contexts.
/// Blocks deletion if any transaction references the asset (preserves history integrity).
pub struct DeleteAssetUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl DeleteAssetUseCase {
    /// Creates a new DeleteAssetUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Deletes an asset, rejecting the request if any transaction references it. The accounts
    /// are asked first: a Cash Asset with a transaction answers `ExistingTransactions`, not
    /// `CashAssetNotEditable`.
    pub async fn delete_asset(&self, asset_id: &str) -> StdResult<(), DeleteAssetError> {
        if self
            .account_service
            .has_holding_entries_for_asset(asset_id)
            .await?
        {
            return Err(DeleteAssetTask::ExistingTransactions.into());
        }
        self.asset_service.delete_asset(asset_id).await?;
        Ok(())
    }
}
