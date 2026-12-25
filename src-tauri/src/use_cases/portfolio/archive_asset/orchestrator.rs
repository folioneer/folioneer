use super::error::{ArchiveAssetError, ArchiveAssetTask};
use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Guards and delegates asset archiving across the asset and account bounded contexts (OQ-6).
pub struct ArchiveAssetUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl ArchiveAssetUseCase {
    /// Creates a new ArchiveAssetUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Archives an asset, rejecting the request if any account holds an active position (OQ-6).
    /// The accounts are asked first: a Cash Asset that is held answers `ActiveHoldings`, not
    /// `CashAssetNotEditable`.
    pub async fn archive_asset(&self, asset_id: &str) -> StdResult<(), ArchiveAssetError> {
        if self
            .account_service
            .has_active_holdings_for_asset(asset_id)
            .await?
        {
            return Err(ArchiveAssetTask::ActiveHoldings.into());
        }
        self.asset_service.archive_asset(asset_id).await?;
        Ok(())
    }
}
