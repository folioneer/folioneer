use super::error::UpdateAssetError;
use crate::context::account::AccountService;
use crate::context::asset::{Asset, AssetService, UpdateAssetDTO};
use std::result::Result as StdResult;
use std::sync::Arc;

/// Edits an asset across the asset and account contexts: the accounts say whether the asset
/// has a transaction, which decides whether its currency may change (AST-042).
pub struct UpdateAssetUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
}

impl UpdateAssetUseCase {
    /// Creates a new UpdateAssetUseCase.
    pub fn new(account_service: Arc<AccountService>, asset_service: Arc<AssetService>) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Edits an asset. A transaction of any kind counts, in any account, archived or not, of
    /// any profile.
    pub async fn update_asset(&self, dto: UpdateAssetDTO) -> StdResult<Asset, UpdateAssetError> {
        let has_transaction = self
            .account_service
            .has_holding_entries_for_asset(&dto.asset_id)
            .await?;
        Ok(self
            .asset_service
            .update_asset(dto, has_transaction)
            .await?)
    }
}
