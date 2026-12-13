use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::use_cases::shared::performance::{
    account_performance_series, AccountPerformanceResponse,
};
use std::result::Result as StdResult;
use std::sync::Arc;

/// Orchestrates a cross-context read of account transactions and asset price
/// history to build per-period performance figures (B18, ADR-013, PRF spec).
pub struct AccountPerformanceUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl AccountPerformanceUseCase {
    /// Creates a new use case instance. The currency service is the valuation
    /// read port for foreign-currency holdings (FXR-042/035).
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// Computes per-period performance for a single account (PRF-016, PRF-020–035,
    /// PRF-040–043), optionally scoped to one asset's position (PRF-080–084).
    pub async fn get_account_performance(
        &self,
        account_id: &str,
        asset_id: Option<&str>,
    ) -> StdResult<AccountPerformanceResponse, AccountError> {
        account_performance_series(
            self.account_service.as_ref(),
            self.asset_service.as_ref(),
            &self.currency_service,
            account_id,
            asset_id,
        )
        .await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
