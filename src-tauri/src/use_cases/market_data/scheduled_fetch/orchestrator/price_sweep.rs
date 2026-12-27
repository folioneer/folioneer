//! The prices of a scheduled run: which assets it covers (SPF-040) and the sweep that reads
//! their daily closes, retried while the provider cannot be reached (SPF-030 to SPF-051).

use super::{ScheduledFetchOrchestrator, ScheduledFetchOutcome};
use crate::context::asset::Asset;
use crate::context::currency::CurrencyPair;
use crate::core::logger::BACKEND;
use crate::use_cases::market_data::shared::price_fetch_failures::PriceFetchFailureReason;
use crate::use_cases::market_data::shared::scope::{
    build_fx_pairs, build_scope, with_reference_pairs,
};
use chrono::NaiveDate;
use std::collections::HashSet;

/// Number of provider-connectivity attempts before a run is recorded as
/// `Failed` (SPF-051).
pub const MAX_RETRY_ATTEMPTS: u32 = 3;

impl ScheduledFetchOrchestrator {
    /// Collects the fetch scope and FX pairs across all accounts' active
    /// holdings (SPF-040, FXR-071). `Err(())` signals a hard lookup failure —
    /// the caller records a `Failed` run.
    pub(super) async fn gather_scope(
        &self,
    ) -> Result<(Vec<(Asset, String)>, Vec<CurrencyPair>), ()> {
        let accounts = match self.account_service.get_all().await {
            Ok(accounts) => accounts,
            Err(error) => {
                tracing::error!(target: BACKEND, err = ?error, "scheduled run: account listing failed");
                return Err(());
            }
        };
        let reference = match self.currency_service.reference_currency().await {
            Ok(reference) => reference,
            Err(error) => {
                tracing::error!(target: BACKEND, err = ?error, "scheduled run: reference currency not read");
                return Err(());
            }
        };
        let account_currencies: Vec<String> = accounts
            .iter()
            .map(|account| account.currency.clone())
            .collect();
        let mut asset_ids: HashSet<String> = HashSet::new();
        let mut fx_inputs: Vec<(String, String)> = Vec::new();
        for account in accounts {
            let holdings = match self
                .account_service
                .get_holdings_for_account(&account.id)
                .await
            {
                Ok(holdings) => holdings,
                Err(error) => {
                    tracing::error!(target: BACKEND, err = ?error, "scheduled run: holdings listing failed");
                    return Err(());
                }
            };
            for holding in holdings.into_iter().filter(|holding| holding.is_active()) {
                fx_inputs.push((account.currency.clone(), holding.asset_id.clone()));
                asset_ids.insert(holding.asset_id);
            }
        }
        let (scope, currency_by_asset) = match build_scope(self.asset_service.as_ref(), asset_ids)
            .await
        {
            Ok(scope_and_currencies) => scope_and_currencies,
            Err(error) => {
                tracing::error!(target: BACKEND, err = ?error, "scheduled run: scope build failed");
                return Err(());
            }
        };
        let fx_pairs = with_reference_pairs(
            build_fx_pairs(fx_inputs, &currency_by_asset),
            account_currencies.iter().map(String::as_str),
            &reference,
        );
        Ok((scope, fx_pairs))
    }

    /// Runs the per-asset daily-close sweep (SPF-030–034, SPF-041). When every
    /// asset in an attempt fails with a provider error — the provider is
    /// unreachable, not missing data — the whole sweep retries up to
    /// [`MAX_RETRY_ATTEMPTS`] with increasing delay before the run is `Failed`
    /// (SPF-051). Returns `(outcome, updated_count, skipped_count)`.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub(super) async fn sweep_prices_with_retry(
        &self,
        scope: &[(Asset, String)],
        from: NaiveDate,
        to: NaiveDate,
    ) -> (ScheduledFetchOutcome, u32, u32) {
        let run_day = to;
        let from = from.to_string();
        let to = to.to_string();
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            let mut updated_count: u32 = 0;
            let mut skipped_count: u32 = 0;
            let mut provider_errors: usize = 0;
            // MKT-220 — what this attempt learned of each asset.
            let mut outcomes: Vec<(String, Option<PriceFetchFailureReason>)> =
                Vec::with_capacity(scope.len());
            for (asset, symbol) in scope {
                match self
                    .price_provider
                    .fetch_daily_closes(symbol, &from, &to)
                    .await
                {
                    Ok(Some(closes)) => {
                        // MKT-230 — the window's reported splits are read beside its closes,
                        // an empty answer included; a failed reading skips the asset as a
                        // failed close request does (MKT-193B, SPF-041).
                        let splits = match self.price_provider.fetch_splits(symbol, &from).await {
                            Ok(splits) => splits,
                            Err(error) => {
                                outcomes.push((
                                    asset.id.clone(),
                                    Some(PriceFetchFailureReason::ProviderUnreachable),
                                ));
                                tracing::warn!(target: BACKEND, symbol = %symbol, err = ?error, "scheduled run: split fetch failed");
                                provider_errors += 1;
                                continue;
                            }
                        };
                        let no_close = closes.is_empty();
                        let recorded = match self
                            .asset_service
                            .record_reported_splits(&asset.id, &from, &splits)
                            .await
                        {
                            Ok(()) if no_close => Ok(0),
                            Ok(()) => {
                                self.asset_service
                                    .record_daily_closes(&asset.id, closes)
                                    .await
                            }
                            Err(error) => Err(error),
                        };
                        match recorded {
                            // SPF-032A/033 — an empty answer is a window with no close to give
                            // (no trading day, or a trading day still in progress): neither
                            // an update nor a skip, and MKT-220 keeps what it had — unless the
                            // asset has had no price for a week (#917): then the provider
                            // stopped quoting it, a skip with no data.
                            Ok(_) if no_close => {
                                if self.quote_stopped(&asset.id, run_day).await {
                                    skipped_count += 1;
                                    outcomes.push((
                                        asset.id.clone(),
                                        Some(PriceFetchFailureReason::NoData),
                                    ));
                                }
                            }
                            // SPF-041 — every close given was refused (MKT-021): nothing written,
                            // a counted skip, as a close that could not be saved.
                            Ok(0) => {
                                skipped_count += 1;
                                outcomes.push((
                                    asset.id.clone(),
                                    Some(PriceFetchFailureReason::NotSaved),
                                ));
                            }
                            Ok(_) => {
                                updated_count += 1;
                                outcomes.push((asset.id.clone(), None));
                            }
                            Err(error) => {
                                outcomes.push((
                                    asset.id.clone(),
                                    Some(PriceFetchFailureReason::NotSaved),
                                ));
                                // SPF-041 — a write failure is a counted silent skip.
                                tracing::warn!(target: BACKEND, asset_id = %asset.id, err = ?error, "scheduled run: recording daily closes failed, asset skipped");
                                skipped_count += 1;
                            }
                        }
                    }
                    // SPF-041 — the provider has no data for this asset.
                    Ok(None) => {
                        skipped_count += 1;
                        outcomes.push((asset.id.clone(), Some(PriceFetchFailureReason::NoData)));
                    }
                    Err(error) => {
                        outcomes.push((
                            asset.id.clone(),
                            Some(PriceFetchFailureReason::ProviderUnreachable),
                        ));
                        tracing::warn!(target: BACKEND, symbol = %symbol, err = ?error, "scheduled run: daily-close fetch failed");
                        provider_errors += 1;
                    }
                }
            }
            // Every asset erroring means the provider is unreachable — retry
            // the whole sweep (SPF-051); a mixed outcome is per-asset skips.
            if provider_errors == scope.len() {
                if attempt >= MAX_RETRY_ATTEMPTS {
                    self.note_outcomes(&outcomes).await;
                    return (ScheduledFetchOutcome::Failed, 0, skipped_count);
                }
                tokio::time::sleep(std::time::Duration::from_millis(500 * u64::from(attempt)))
                    .await;
                continue;
            }
            skipped_count += provider_errors as u32;
            self.note_outcomes(&outcomes).await;
            return (
                ScheduledFetchOutcome::Succeeded,
                updated_count,
                skipped_count,
            );
        }
    }

    /// MKT-220 — writes what the run's final attempt learned of each asset: `None` when it
    /// was priced, the reason otherwise. A failed write never fails the run.
    async fn note_outcomes(&self, outcomes: &[(String, Option<PriceFetchFailureReason>)]) {
        let Some(failures) = &self.fetch_failures else {
            return;
        };
        let now = (self.clock)();
        for (asset_id, failure) in outcomes {
            let written = match failure {
                None => failures.clear(asset_id).await,
                Some(reason) => failures.record(asset_id, *reason, now).await,
            };
            if let Err(error) = written {
                tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?error, "scheduled run: recording why an asset was not priced failed (MKT-220)");
            }
        }
    }

    /// SPF-032A/B (owner, 2026-11-22, #917) — a known symbol served no close has stopped being
    /// quoted when the asset's latest recorded price is 7 days or more before the run's day,
    /// or it has none: a week always holds a trading day (MKT-196). A price that cannot be
    /// read counts nothing, as a shorter gap does.
    async fn quote_stopped(&self, asset_id: &str, run_day: NaiveDate) -> bool {
        const QUOTE_STOPPED_DAYS: i64 = 7;
        match self.asset_service.get_latest_price(asset_id).await {
            Ok(None) => true,
            Ok(Some(price)) => NaiveDate::parse_from_str(&price.date, "%Y-%m-%d")
                .is_ok_and(|date| (run_day - date).num_days() >= QUOTE_STOPPED_DAYS),
            Err(error) => {
                tracing::warn!(target: BACKEND, asset_id = %asset_id, err = ?error, "scheduled run: latest price unreadable, an empty answer counts nothing");
                false
            }
        }
    }
}
