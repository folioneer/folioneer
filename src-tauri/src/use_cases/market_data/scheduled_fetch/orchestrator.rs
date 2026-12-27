//! Orchestrates the scheduled daily price download (SPF spec): configuring the
//! OS schedule (`configure`), reporting status (`status`), and running the
//! actual sweep (`run_scheduled_fetch`) — invisibly, once per day, with
//! catch-up and backfill.

use crate::context::account::AccountService;
use crate::context::asset::{AssetServiceContract, PriceProvider};
use crate::context::currency::CurrencyService;
use crate::context::profile::across_profiles;
use crate::shared::domain::iso_date::from_chrono;
use crate::shared::infrastructure::scheduler::DailyFetchScheduler;
use crate::use_cases::market_data::shared::price_fetch_failures::PriceFetchFailureRepository;
use crate::use_cases::market_data::shared::price_fetch_log::PriceFetchLogRepository;
use chrono::{NaiveDate, NaiveDateTime};
use std::sync::Arc;

use super::error::ScheduledFetchError;
use super::repository::{
    ScheduledFetchConfiguration, ScheduledFetchOutcome, ScheduledFetchRepository,
    ScheduledFetchRun, ScheduledFetchStatus,
};

/// The assets a run covers and the sweep of their prices.
mod price_sweep;

pub use price_sweep::MAX_RETRY_ATTEMPTS;

/// Injectable source of "now" so tests can fix the current wall-clock moment
/// deterministically (mirrors `use_cases::market_data::asset_price_fetch::dispatcher::Clock`,
/// extended to a full timestamp — SPF-021's guard needs to know whether
/// *today's* trigger time has already passed, not just the calendar date).
pub type Clock = Arc<dyn Fn() -> NaiveDateTime + Send + Sync>;

/// Maximum number of days the daily-close / rate backfill looks back (SPF-031/036).
pub const BACKFILL_CAP_DAYS: i64 = 30;

/// Orchestrates the scheduled-fetch configuration and run pipeline.
pub struct ScheduledFetchOrchestrator {
    account_service: Arc<AccountService>,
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
        account_service: Arc<AccountService>,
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
        // MKT-201 — a run that updated at least one asset is a fetch on this computer. A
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
            .refresh_all_rates_range(pairs, from_chrono(from), from_chrono(to))
            .await
        {
            tracing::warn!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: FX range refresh failed (SPF-039 — price outcome unaffected)");
        }
    }

    /// Persists a run record (SPF-050 — every path records).
    async fn record(&self, run: ScheduledFetchRun) -> Result<(), ScheduledFetchError> {
        self.repository.record_run(run).await.map_err(|error| {
            tracing::error!(target: crate::core::logger::BACKEND, err = ?error, "scheduled run: recording the run failed");
            ScheduledFetchError::DatabaseError
        })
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
