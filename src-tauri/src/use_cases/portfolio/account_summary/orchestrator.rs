use crate::context::account::{AccountError, AccountService};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::CurrencyService;
use crate::use_cases::portfolio::shared::account_summaries::SummaryReader;
pub use crate::use_cases::portfolio::shared::account_summaries::{
    AccountSummaries, AccountSummary, PortfolioTotal,
};
pub use crate::use_cases::portfolio::shared::outdated_prices::OutdatedHoldingPrice;
use std::result::Result as StdResult;
use std::sync::Arc;

/// Orchestrates a cross-context read of account + asset data to build the
/// Accounts-list view (ACC-021, B18).
pub struct AccountSummaryUseCase {
    account_service: Arc<AccountService>,
    reader: SummaryReader,
}

impl AccountSummaryUseCase {
    /// Creates a new use case instance. The currency service is the valuation
    /// read port for foreign-currency holdings (FXR-041/035).
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            reader: SummaryReader::new(account_service.clone(), asset_service, currency_service),
            account_service,
        }
    }

    /// ACC-051A — the summaries of the profile in use, only the accounts in `holder`'s name
    /// (case ignored) when one is given; the total and the holders stay every account's.
    pub async fn get_account_summaries_for_holder(
        &self,
        holder: Option<String>,
    ) -> StdResult<AccountSummaries, AccountError> {
        let mut read = self.get_account_summaries().await?;
        // ACC-051A — a blank holder reads every account.
        let wanted = holder
            .map(|holder| holder.trim().to_lowercase())
            .filter(|holder| !holder.is_empty());
        if let Some(wanted) = wanted {
            read.summaries.retain(|summary| {
                summary
                    .holder
                    .as_ref()
                    .is_some_and(|named| named.to_lowercase() == wanted)
            });
        }
        Ok(read)
    }

    /// Builds a summary row for every account of the profile in use (PFL-050).
    pub async fn get_account_summaries(&self) -> StdResult<AccountSummaries, AccountError> {
        let accounts = self.account_service.accounts_in_use().await?;
        self.reader.summaries_of(accounts).await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
