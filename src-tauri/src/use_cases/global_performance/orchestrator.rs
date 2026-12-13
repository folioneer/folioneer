use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::use_cases::shared::global_performance::PerformanceAggregator;
use crate::use_cases::shared::performance::{
    account_performance_series, AccountPerformanceResponse,
};
use std::result::Result as StdResult;
use std::sync::Arc;

/// Orchestrates the portfolio-wide performance read (GPF spec): all accounts —
/// or one asset's positions across all accounts — aggregated in the reference
/// currency, with the single-account scopes served by the shared performance
/// series engine (B18, ADR-013).
pub struct GlobalPerformanceUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
    aggregator: PerformanceAggregator,
}

impl GlobalPerformanceUseCase {
    /// Creates a new use case instance. The currency service resolves both the
    /// per-holding valuation rates (FXR-042/035) and the account-currency →
    /// reference-currency conversion (GPF-020/030).
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            aggregator: PerformanceAggregator::new(
                account_service.clone(),
                asset_service.clone(),
                Arc::clone(&currency_service),
            ),
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// Computes per-period performance for the requested scope (GPF-010): with
    /// an `account_id` the read is the single-account series of
    /// `get_account_performance` (PRF-010–084) for that account and optional
    /// asset; without one, every account — or every position of the scoped
    /// asset — is aggregated in the reference currency (GPF-011–041).
    pub async fn get_global_performance(
        &self,
        account_id: Option<&str>,
        asset_id: Option<&str>,
    ) -> StdResult<AccountPerformanceResponse, AccountError> {
        match account_id {
            Some(account_id) => {
                account_performance_series(
                    self.account_service.as_ref(),
                    self.asset_service.as_ref(),
                    &self.currency_service,
                    account_id,
                    asset_id,
                )
                .await
            }
            None => {
                let accounts = self.account_service.accounts_in_use().await?;
                self.aggregator
                    .aggregate_across_accounts(accounts, asset_id)
                    .await
            }
        }
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
