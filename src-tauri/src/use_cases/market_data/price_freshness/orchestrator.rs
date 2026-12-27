//! Reads how fresh the holdings' prices are (MKT-200) and when this installation last
//! fetched prices (MKT-201).

use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;
use specta::Type;

use super::error::PriceFreshnessError;
use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::iso_text;
use crate::use_cases::market_data::shared::price_fetch_log::PriceFetchLogRepository;

/// The two figures behind the header's price item (MKT-202).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct PriceFreshness {
    /// Date (`YYYY-MM-DD`) of the newest price recorded for a currently held asset
    /// (MKT-200); `None` without a held, priced asset.
    pub newest_price_date: Option<String>,
    /// Local wall-clock moment (`YYYY-MM-DDTHH:MM:SS`) this installation last fetched
    /// prices, in the app or by a scheduled download (MKT-201); `None` if it never did.
    pub last_fetch_at: Option<String>,
}

/// Cross-context read over the account holdings, the asset prices and this
/// installation's fetch records.
pub struct PriceFreshnessUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    fetch_log: Arc<dyn PriceFetchLogRepository>,
}

impl PriceFreshnessUseCase {
    /// Creates the use case over its three read sources.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        fetch_log: Arc<dyn PriceFetchLogRepository>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            fetch_log,
        }
    }

    /// Reads both figures (MKT-200/201).
    pub async fn read(&self) -> Result<PriceFreshness, PriceFreshnessError> {
        Ok(PriceFreshness {
            newest_price_date: self.newest_price_date().await?,
            last_fetch_at: self.last_fetch_at().await?,
        })
    }

    /// MKT-200 — the newest price date among the assets held in any account of the profile in use.
    async fn newest_price_date(&self) -> Result<Option<String>, PriceFreshnessError> {
        let accounts = self.account_service.accounts_in_use().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "price_freshness: listing accounts failed");
            PriceFreshnessError::DatabaseError
        })?;
        let mut held_asset_ids: HashSet<String> = HashSet::new();
        for account in &accounts {
            let holdings = self
                .account_service
                .get_holdings_for_account(&account.id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, account_id = %account.id, err = ?e, "price_freshness: listing holdings failed");
                    PriceFreshnessError::DatabaseError
                })?;
            held_asset_ids.extend(
                holdings
                    .into_iter()
                    .filter(|holding| holding.is_active())
                    .map(|holding| holding.asset_id),
            );
        }
        let mut newest: Option<String> = None;
        for asset_id in &held_asset_ids {
            let latest = self.asset_service.get_latest_price(asset_id).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "price_freshness: reading the latest price failed");
                PriceFreshnessError::DatabaseError
            })?;
            // ISO dates order as text, and no date orders before any.
            newest = newest.max(latest.map(|price| iso_text(price.date)));
        }
        Ok(newest)
    }

    /// MKT-201 — the moment this installation last completed a price fetch.
    async fn last_fetch_at(&self) -> Result<Option<String>, PriceFreshnessError> {
        self.fetch_log.last_completed_at().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "price_freshness: reading the fetch log failed");
            PriceFreshnessError::DatabaseError
        })
    }
}
