//! Orchestrates the scheduled daily price download (SPF spec): configuring the
//! OS schedule (`configure`), reporting status (`status`), and running the
//! actual sweep (`run_scheduled_fetch`) — invisibly, once per day, with
//! catch-up and backfill.

use crate::context::account::AccountServiceContract;
use crate::context::asset::{AssetServiceContract, PriceProvider};
use crate::context::currency::CurrencyService;
use crate::context::profile::across_profiles;
use crate::shared::infrastructure::scheduler::DailyFetchScheduler;
use crate::use_cases::market_data::shared::price_fetch_failures::{
    PriceFetchFailureReason, PriceFetchFailureRepository,
};
use crate::use_cases::market_data::shared::price_fetch_log::PriceFetchLogRepository;
use chrono::{NaiveDate, NaiveDateTime};
use std::sync::Arc;

use super::error::ScheduledFetchError;
use super::repository::{
    ScheduledFetchConfiguration, ScheduledFetchOutcome, ScheduledFetchRepository,
    ScheduledFetchRun, ScheduledFetchStatus,
};

/// Injectable source of "now" so tests can fix the current wall-clock moment
/// deterministically (mirrors `use_cases::market_data::asset_price_fetch::dispatcher::Clock`,
/// extended to a full timestamp — SPF-021's guard needs to know whether
/// *today's* trigger time has already passed, not just the calendar date).
pub type Clock = Arc<dyn Fn() -> NaiveDateTime + Send + Sync>;

/// Maximum number of days the daily-close / rate backfill looks back (SPF-031/036).
pub const BACKFILL_CAP_DAYS: i64 = 30;

/// Number of provider-connectivity attempts before a run is recorded as
/// `Failed` (SPF-051).
pub const MAX_RETRY_ATTEMPTS: u32 = 3;

/// Orchestrates the scheduled-fetch configuration and run pipeline.
pub struct ScheduledFetchOrchestrator {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    price_provider: Arc<dyn PriceProvider>,
    currency_service: Arc<CurrencyService>,
    repository: Arc<dyn ScheduledFetchRepository>,
    scheduler: Arc<dyn DailyFetchScheduler>,
    clock: Clock,
    fetch_log: Option<Arc<dyn PriceFetchLogRepository>>,
    fetch_failures: Option<Arc<dyn PriceFetchFailureRepository>>,
}

impl ScheduledFetchOrchestrator {
    /// Creates a new orchestrator.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        price_provider: Arc<dyn PriceProvider>,
        currency_service: Arc<CurrencyService>,
        repository: Arc<dyn ScheduledFetchRepository>,
        scheduler: Arc<dyn DailyFetchScheduler>,
        clock: Clock,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            price_provider,
            currency_service,
            repository,
            scheduler,
            clock,
            fetch_log: None,
            fetch_failures: None,
        }
    }

    /// Records the moment of each run that updated at least one asset in this
    /// installation's fetch log (MKT-201).
    pub fn with_fetch_log(mut self, fetch_log: Arc<dyn PriceFetchLogRepository>) -> Self {
        self.fetch_log = Some(fetch_log);
        self
    }

    /// Records, per asset, why the run could not price it, and forgets the failure of each
    /// asset it priced (MKT-220).
    pub fn with_fetch_failures(
        mut self,
        fetch_failures: Arc<dyn PriceFetchFailureRepository>,
    ) -> Self {
        self.fetch_failures = Some(fetch_failures);
        self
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
                tracing::warn!(target: crate::core::logger::BACKEND, asset_id = %asset_id, err = ?error, "scheduled run: recording why an asset was not priced failed (MKT-220)");
            }
        }
    }

    /// Applies a configuration change (SPF-010–013, SPF-019): validates the
    /// trigger time, registers/re-registers the OS schedule when `enabled`
    /// (or removes it when not) **before** persisting — so the stored
    /// configuration never contradicts the OS schedule (SPF-013). On a
    /// registration/removal failure, the configuration is left unchanged.
    pub async fn configure(
        &self,
        enabled: bool,
        trigger_time: String,
    ) -> Result<(), ScheduledFetchError> {
        let configuration = ScheduledFetchConfiguration::new(enabled, trigger_time)?;
        if configuration.enabled {
            self.scheduler
                .register(&configuration.trigger_time)
                .await
                .map_err(|error| {
                    tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "OS schedule registration failed");
                    ScheduledFetchError::ScheduleRegistrationFailed
                })?;
        } else {
            self.scheduler.remove().await.map_err(|error| {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "OS schedule removal failed");
                ScheduledFetchError::ScheduleRemovalFailed
            })?;
        }
        self.repository
            .save_configuration(configuration.enabled, &configuration.trigger_time)
            .await
            .map_err(|error| {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "saving scheduled-fetch configuration failed");
                ScheduledFetchError::DatabaseError
            })?;
        Ok(())
    }

    /// Returns the current configuration and the most recent run, or `None`
    /// for `last_run` on a fresh install (SPF-052).
    pub async fn status(&self) -> Result<ScheduledFetchStatus, ScheduledFetchError> {
        let configuration = self
            .repository
            .get_configuration()
            .await
            .map_err(|error| {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "reading scheduled-fetch configuration failed");
                ScheduledFetchError::DatabaseError
            })?;
        let last_run = self.repository.last_run().await.map_err(|error| {
            tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "reading last scheduled-fetch run failed");
            ScheduledFetchError::DatabaseError
        })?;
        Ok(ScheduledFetchStatus {
            configuration,
            last_run,
        })
    }

    /// Verifies and silently repairs the OS schedule against the stored
    /// configuration on app start (SPF-015): re-registers a missing/stale
    /// entry when enabled, removes a leftover when disabled. Failures are
    /// logged, never surfaced — the next app start retries.
    pub async fn self_heal(&self) {
        let configuration = match self.repository.get_configuration().await {
            Ok(configuration) => configuration,
            Err(error) => {
                tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "self-heal: configuration read failed");
                return;
            }
        };
        let outcome = if configuration.enabled {
            self.scheduler.register(&configuration.trigger_time).await
        } else {
            match self.scheduler.is_registered().await {
                Ok(true) => self.scheduler.remove().await,
                Ok(false) => Ok(()),
                Err(error) => Err(error),
            }
        };
        if let Err(error) = outcome {
            tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "self-heal: OS schedule repair failed");
        }
    }

    /// SPF-015, SPF-070 — the schedule follows whether an External provider is chosen: back
    /// as configured with one, gone without. The stored configuration is never written.
    pub async fn follow_provider(&self, on: bool) {
        if on {
            self.self_heal().await;
        } else {
            drop_schedule_without_provider(self.scheduler.as_ref()).await;
        }
    }

    /// Runs the scheduled-fetch sweep (SPF-020–SPF-053): resolves the latest
    /// pending trigger, exits early under the once-per-day guard (SPF-021),
    /// builds the fetch scope (SPF-040), records daily closes and FX rates
    /// with independent outcomes (SPF-030–039), and always records the run
    /// (SPF-050).
    pub async fn run_scheduled_fetch(&self) -> Result<ScheduledFetchRun, ScheduledFetchError> {
        let configuration = self
            .repository
            .get_configuration()
            .await
            .map_err(|error| {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: configuration read failed");
                ScheduledFetchError::DatabaseError
            })?;
        let now = (self.clock)();
        let trigger_date = latest_pending_trigger(now, &configuration.trigger_time);
        let executed_at = now.format("%Y-%m-%dT%H:%M:%S").to_string();

        let last_success = self.repository.last_successful_run().await.map_err(|error| {
            tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: last-successful-run read failed");
            ScheduledFetchError::DatabaseError
        })?;

        // SPF-021 — the once-per-day guard: exit before any external call when
        // a successful run already settled this trigger day.
        if last_success
            .as_ref()
            .is_some_and(|run| run.trigger_date >= trigger_date.to_string())
        {
            let run = ScheduledFetchRun::new(
                executed_at,
                trigger_date.to_string(),
                ScheduledFetchOutcome::SkippedAlreadyRun,
                0,
                0,
            );
            self.record(run.clone()).await?;
            return Ok(run);
        }

        let last_success_date = last_success
            .as_ref()
            .and_then(|run| run.trigger_date.parse::<NaiveDate>().ok());
        let (from, to) = backfill_window(last_success_date, trigger_date);

        // SPF-040 — scope: active holdings across all accounts, minus cash /
        // locked / non-derivable assets. A hard failure building the scope is
        // still a recorded run (SPF-050).
        let (scope, fx_pairs) = match across_profiles(self.gather_scope()).await {
            Ok(scope_and_pairs) => scope_and_pairs,
            Err(()) => {
                // SPF-039 — the rates are refreshed whatever the price portion did: the pairs
                // already persisted, as the scope that would add more could not be read.
                self.refresh_rates(Vec::new(), from, to).await;
                let run = ScheduledFetchRun::new(
                    executed_at,
                    trigger_date.to_string(),
                    ScheduledFetchOutcome::Failed,
                    0,
                    0,
                );
                self.record(run.clone()).await?;
                return Ok(run);
            }
        };

        let run = if scope.is_empty() {
            // SPF-042 — an empty scope is a quiet success.
            ScheduledFetchRun::new(
                executed_at,
                trigger_date.to_string(),
                ScheduledFetchOutcome::Succeeded,
                0,
                0,
            )
        } else {
            let (outcome, updated_count, skipped_count) =
                self.sweep_prices_with_retry(&scope, from, to).await;
            ScheduledFetchRun::new(
                executed_at,
                trigger_date.to_string(),
                outcome,
                updated_count,
                skipped_count,
            )
        };
        // SPF-039, SPF-042 — the rates are refreshed whatever the price portion did, an empty
        // scope included; SPF-039A — a rate failure is logged and never changes the run;
        // SPF-039B — the next run's window asks again from the day before its trigger day.
        self.refresh_rates(fx_pairs, from, to).await;

        self.record(run.clone()).await?;
        // MKT-201 — a run that updated at least one asset is a fetch on this device. A
        // failed write never fails the run, which is already recorded.
        if run.updated_count > 0 {
            if let Some(fetch_log) = &self.fetch_log {
                if let Err(error) = fetch_log.record_completed(now).await {
                    tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: recording the fetch moment failed (MKT-201)");
                }
            }
        }
        Ok(run)
    }

    /// SPF-035–039 — refreshes the rates of the window for `pairs` and every pair already
    /// persisted; a failure is logged and never changes the run (SPF-039A).
    async fn refresh_rates(
        &self,
        pairs: Vec<crate::context::currency::CurrencyPair>,
        from: NaiveDate,
        to: NaiveDate,
    ) {
        if let Err(error) = self
            .currency_service
            .refresh_all_rates_range(pairs, &from.to_string(), &to.to_string())
            .await
        {
            tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: FX range refresh failed (SPF-039 — price outcome unaffected)");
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
                tracing::warn!(target: crate::core::logger::BACKEND, asset_id = %asset_id, err = ?error, "scheduled run: latest price unreadable, an empty answer counts nothing");
                false
            }
        }
    }

    /// Persists a run record (SPF-050 — every path records).
    async fn record(&self, run: ScheduledFetchRun) -> Result<(), ScheduledFetchError> {
        self.repository.record_run(run).await.map_err(|error| {
            tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: recording the run failed");
            ScheduledFetchError::DatabaseError
        })
    }

    /// Collects the fetch scope and FX pairs across all accounts' active
    /// holdings (SPF-040, FXR-071). `Err(())` signals a hard lookup failure —
    /// the caller records a `Failed` run.
    async fn gather_scope(
        &self,
    ) -> Result<
        (
            Vec<(crate::context::asset::Asset, String)>,
            Vec<crate::context::currency::CurrencyPair>,
        ),
        (),
    > {
        let accounts = match self.account_service.get_all().await {
            Ok(accounts) => accounts,
            Err(error) => {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: account listing failed");
                return Err(());
            }
        };
        let reference = match self.currency_service.reference_currency().await {
            Ok(reference) => reference,
            Err(error) => {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: reference currency not read");
                return Err(());
            }
        };
        let account_currencies: Vec<String> = accounts
            .iter()
            .map(|account| account.currency.clone())
            .collect();
        let mut asset_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut fx_inputs: Vec<(String, String)> = Vec::new();
        for account in accounts {
            let holdings = match self
                .account_service
                .get_holdings_for_account(&account.id)
                .await
            {
                Ok(holdings) => holdings,
                Err(error) => {
                    tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: holdings listing failed");
                    return Err(());
                }
            };
            for holding in holdings.into_iter().filter(|holding| holding.is_active()) {
                fx_inputs.push((account.currency.clone(), holding.asset_id.clone()));
                asset_ids.insert(holding.asset_id);
            }
        }
        let (scope, currency_by_asset) = match super::super::shared::scope::build_scope(
            self.asset_service.as_ref(),
            asset_ids,
        )
        .await
        {
            Ok(scope_and_currencies) => scope_and_currencies,
            Err(error) => {
                tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: scope build failed");
                return Err(());
            }
        };
        let fx_pairs = super::super::shared::scope::with_reference_pairs(
            super::super::shared::scope::build_fx_pairs(fx_inputs, &currency_by_asset),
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
    async fn sweep_prices_with_retry(
        &self,
        scope: &[(crate::context::asset::Asset, String)],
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
                                tracing::warn!(target: crate::core::logger::BACKEND, symbol = %symbol, err = ?error, "scheduled run: split fetch failed");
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
                                tracing::warn!(target: crate::core::logger::BACKEND, asset_id = %asset.id, err = ?error, "scheduled run: recording daily closes failed, asset skipped");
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
                        tracing::warn!(target: crate::core::logger::BACKEND, symbol = %symbol, err = ?error, "scheduled run: daily-close fetch failed");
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
}

/// Resolves the latest pending trigger day (SPF-021): today when the
/// configured trigger time has already passed at `now`, otherwise yesterday.
/// A malformed stored trigger time (impossible after SPF-019 validation)
/// falls back to treating the trigger as already passed.
fn latest_pending_trigger(now: NaiveDateTime, trigger_time: &str) -> NaiveDate {
    let trigger =
        chrono::NaiveTime::parse_from_str(trigger_time, "%H:%M").unwrap_or(chrono::NaiveTime::MIN);
    if now.time() >= trigger {
        now.date()
    } else {
        now.date() - chrono::Duration::days(1)
    }
}

/// Computes the `[from, to]` backfill window for the daily-close / rate fetch
/// (SPF-031/036): the day before `last_success`'s trigger day through `today`. A market
/// still open at that trigger — a session dated the day before it, east of the market —
/// has its close written now (SPF-033). Capped at [`BACKFILL_CAP_DAYS`] days back when
/// `last_success` is absent or older than the cap.
pub fn backfill_window(
    last_success: Option<NaiveDate>,
    today: NaiveDate,
) -> (NaiveDate, NaiveDate) {
    let capped_from = today - chrono::Duration::days(BACKFILL_CAP_DAYS);
    let from = match last_success {
        Some(date) => (date - chrono::Duration::days(1)).max(capped_from),
        None => capped_from,
    };
    (from, today)
}

/// SPF-070 — with no External provider chosen, a computer owns no scheduled fetch: it
/// registers none, and removes one left with the operating system, so nothing wakes up to
/// fetch what cannot be fetched. The stored configuration is untouched, so choosing a
/// provider again honours it (SPF-015).
///
/// Failures are logged, never surfaced: this runs at start-up, and a schedule that
/// could not be removed is retried at the next one.
async fn drop_schedule_without_provider(scheduler: &dyn DailyFetchScheduler) {
    match scheduler.is_registered().await {
        Ok(false) => {}
        Ok(true) => {
            if let Err(error) = scheduler.remove().await {
                tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "no External provider: leftover schedule not removed (SPF-070)");
            } else {
                tracing::info!(target: crate::core::logger::BACKEND, "no External provider: leftover schedule removed (SPF-070)");
            }
        }
        Err(error) => {
            tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "no External provider: schedule state unreadable (SPF-070)");
        }
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
