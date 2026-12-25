//! Orchestrates the user-triggered historical exchange-rate backfill
//! (FXR-110–114): anchors the range seven days before the earliest transaction date across
//! all accounts (FXR-111) and delegates the dated-series fetch/write to the
//! currency service.

use crate::shared::domain::iso_date::iso_text;
use jiff::civil::Date;
use jiff::ToSpan;
use std::sync::Arc;

use crate::context::account::AccountService;
use crate::context::asset::AssetServiceContract;
use crate::context::currency::{CurrencyError, CurrencyService};
use crate::context::profile::across_profiles;
use crate::core::logger::BACKEND;
use crate::use_cases::market_data::shared::scope::holding_fx_pairs;

use super::error::RateHistoryBackfillError;

/// Orchestrates the historical rate backfill for the Currency Rates view.
pub struct RateHistoryBackfillUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl RateHistoryBackfillUseCase {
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

    /// Follows the pairs of active foreign holdings, then backfills dated daily rates
    /// for every persisted pair from seven days before the earliest transaction date across
    /// every profile's accounts (PFL-051C) through today (FXR-111/112).
    /// Returns the number of rate rows written; zero when there is nothing to
    /// anchor the range on (FXR-111).
    pub async fn backfill(&self) -> Result<u32, RateHistoryBackfillError> {
        across_profiles(self.backfill_within_reach()).await
    }

    async fn backfill_within_reach(&self) -> Result<u32, RateHistoryBackfillError> {
        let accounts = self.account_service.get_all().await.map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "rate backfill: account listing failed");
            RateHistoryBackfillError::DatabaseError
        })?;

        let mut earliest: Option<Date> = None;
        for account in accounts {
            let transactions = self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await
                .map_err(|error| {
                    tracing::error!(target: BACKEND, err = ?error, "rate backfill: transaction listing failed");
                    RateHistoryBackfillError::DatabaseError
                })?;
            let first = transactions
                .iter()
                .map(|transaction| transaction.date)
                .min();
            earliest = match (earliest, first) {
                (Some(one), Some(other)) => Some(one.min(other)),
                (one, other) => one.or(other),
            };
        }

        let Some(earliest) = earliest else {
            return Ok(0);
        };
        // FXR-111 — a first transaction dated on a day without a rate takes the last before it.
        let from = iso_text(earliest.saturating_sub(7_i64.days()));
        let to = chrono::Local::now().date_naive().to_string();
        // FXR-112 — follow the pairs of active foreign holdings before fetching.
        let reference = self.currency_service.reference_currency().await.map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "rate backfill: reference currency not read");
            RateHistoryBackfillError::DatabaseError
        })?;
        let pairs = holding_fx_pairs(
            self.account_service.as_ref(),
            self.asset_service.as_ref(),
            &reference,
        )
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "rate backfill: holding lookup failed");
            RateHistoryBackfillError::DatabaseError
        })?;

        self.currency_service
            .backfill_rates_range(pairs, &from, &to)
            .await
            .map_err(|error| match error {
                CurrencyError::ProviderUnreachable => RateHistoryBackfillError::ProviderUnreachable,
                other => {
                    tracing::error!(target: BACKEND, err = ?other, "rate backfill: range write failed");
                    RateHistoryBackfillError::DatabaseError
                }
            })
    }
}
