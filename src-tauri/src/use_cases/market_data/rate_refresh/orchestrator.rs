use std::sync::Arc;

use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::context::profile::across_profiles;
use crate::core::logger::BACKEND;
use crate::use_cases::market_data::shared::scope::holding_fx_pairs;

use super::error::RateRefreshError;

/// Orchestrates the launch rate refresh (FXR-075).
pub struct RateRefreshUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl RateRefreshUseCase {
    /// Creates a new use case.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// Ensures the pairs of active foreign holdings, then records the current rate of
    /// every persisted pair (FXR-071/075). A provider failure is silent (FXR-070/073):
    /// only a lookup or a write the database refuses is an error.
    pub async fn refresh(&self) -> Result<(), RateRefreshError> {
        let reference = self.currency_service.reference_currency().await.map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "rate refresh: reference currency not read");
            RateRefreshError::DatabaseError
        })?;
        let pairs = across_profiles(holding_fx_pairs(
            self.account_service.as_ref(),
            self.asset_service.as_ref(),
            &reference,
        ))
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "rate refresh: holding lookup failed");
            RateRefreshError::DatabaseError
        })?;
        self.currency_service
            .refresh_all_rates(pairs)
            .await
            .map_err(|error| {
                tracing::error!(target: BACKEND, err = ?error, "rate refresh: rate write failed");
                RateRefreshError::DatabaseError
            })
    }
}
