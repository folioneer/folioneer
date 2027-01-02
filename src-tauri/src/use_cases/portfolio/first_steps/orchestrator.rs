//! Reads the first steps (FST-010 to FST-022): never stored, read again each time (FST-020).

use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use specta::Type;

use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use crate::core::cash::is_cash_asset;
use crate::core::logger::BACKEND;
use crate::core::PortfolioStore;

/// FST-010 — the steps a new portfolio goes through, each done or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct FirstSteps {
    /// FST-011 — the profile in use holds an account.
    pub account: bool,
    /// FST-012 — one of the profile in use's accounts holds a transaction on an asset
    /// other than cash.
    pub holdings: bool,
    /// FST-013 — an External provider is chosen on this computer, or an asset has a recorded
    /// price.
    pub prices: bool,
    /// FST-014 — the portfolio was saved to a backup file, or restored from one.
    pub backup: bool,
}

/// Whether an External provider is chosen on this computer (MKT-214).
pub type ProviderChosen = Arc<dyn Fn() -> bool + Send + Sync>;

/// FST-014 — what the portfolio keeps of its backups.
#[async_trait]
pub trait BackupsKept: Send + Sync {
    /// Whether the portfolio was saved to a backup, or restored from one.
    async fn was_backed_up(&self) -> anyhow::Result<bool>;
}

#[async_trait]
impl BackupsKept for PortfolioStore {
    async fn was_backed_up(&self) -> anyhow::Result<bool> {
        PortfolioStore::was_backed_up(self).await
    }
}

/// Cross-context read over the user's accounts, the assets' prices and the provider choice.
pub struct FirstStepsUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    provider_chosen: ProviderChosen,
    backups: Arc<dyn BackupsKept>,
}

impl FirstStepsUseCase {
    /// Creates the use case over the user's portfolio, never the demo's (FST-021).
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        provider_chosen: ProviderChosen,
        backups: Arc<dyn BackupsKept>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            provider_chosen,
            backups,
        }
    }

    /// FST-010 — every step as the portfolio stands; a part that cannot be read is not met,
    /// and the others are reported as they are (FST-022).
    pub async fn read(&self) -> FirstSteps {
        let accounts = match self.account_service.accounts_in_use().await {
            Ok(accounts) => accounts,
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "first_steps: listing the accounts failed");
                Vec::new()
            }
        };
        let mut holdings = false;
        for account in &accounts {
            match self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await
            {
                Ok(transactions) if transactions.iter().any(|t| !is_cash_asset(&t.asset_id)) => {
                    holdings = true;
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::error!(target: BACKEND, account_id = %account.id, err = ?e, "first_steps: reading an account's transactions failed");
                }
            }
        }
        FirstSteps {
            account: !accounts.is_empty(),
            holdings,
            prices: (self.provider_chosen)() || self.a_price_is_recorded().await,
            backup: self.a_backup_was_saved().await,
        }
    }

    /// FST-014 — whether the portfolio was saved to a backup, or restored from one.
    async fn a_backup_was_saved(&self) -> bool {
        self.backups.was_backed_up().await.unwrap_or_else(|e| {
            tracing::error!(target: BACKEND, err = ?e, "first_steps: whether a backup was saved could not be read");
            false
        })
    }

    /// FST-013 — whether an asset of the portfolio has a recorded price, whatever recorded it.
    async fn a_price_is_recorded(&self) -> bool {
        let assets = match self.asset_service.get_non_cash_assets().await {
            Ok(assets) => assets,
            Err(e) => {
                tracing::error!(target: BACKEND, err = ?e, "first_steps: listing the assets failed");
                return false;
            }
        };
        for asset in &assets {
            match self.asset_service.get_latest_price(&asset.id).await {
                Ok(Some(_)) => return true,
                Ok(None) => {}
                Err(e) => {
                    tracing::error!(target: BACKEND, asset_id = %asset.id, err = ?e, "first_steps: reading an asset's price failed");
                }
            }
        }
        false
    }
}
