use super::error::FeeGenerationError;
use crate::context::account::EntryDate;
use crate::context::account::{AccountError, AccountService};
use crate::context::fee_schedule::{generated_deduction_id, FeeSchedule, FeeScheduleService};
use crate::context::profile::across_profiles;
use crate::core::logger::BACKEND;
use crate::shared::infrastructure::uow::TransactionManager;
use jiff::civil::Date;
use std::collections::HashMap;
use std::sync::Arc;

/// Orchestrates periodic management fee deduction across all active fee schedules
/// (FEE-040 — lazy catch-up generation).
pub struct FeeGenerationOrchestrator {
    account_service: Arc<AccountService>,
    fee_schedules: Arc<FeeScheduleService>,
    transactions: Arc<dyn TransactionManager>,
}

impl FeeGenerationOrchestrator {
    /// Creates a new orchestrator.
    pub fn new(
        account_service: Arc<AccountService>,
        fee_schedules: Arc<FeeScheduleService>,
        transactions: Arc<dyn TransactionManager>,
    ) -> Self {
        Self {
            account_service,
            fee_schedules,
            transactions,
        }
    }

    /// Applies all due management fee deductions across every active fee schedule
    /// (FEE-040/041/042/043/044/045/047). The account judges each due period in turn, which
    /// gives the sequential per-period reduction and the oversell guard.
    pub async fn apply_due_fee_deductions(&self) -> Result<(), FeeGenerationError> {
        // PFL-051C — every profile's schedules.
        across_profiles(self.apply_due_within_reach()).await
    }

    async fn apply_due_within_reach(&self) -> Result<(), FeeGenerationError> {
        let today = crate::core::civil_today();
        let schedules = self.fee_schedules.active().await?;
        // FEE-078 / ACC-062 — schedules of archived accounts, and of accounts with
        // management fees disabled, are paused: skipped without advancing the cursor, so re-enabling
        // backfills the paused periods on the next run. Each account is loaded
        // once, not once per schedule.
        let mut generates_by_account: HashMap<String, bool> = HashMap::new();
        // reviewer-backend FP: the Entry API would hold the map borrow across
        // the get_by_id await; contains_key + insert is clearer here (2026-07-05).
        for schedule in &schedules {
            if !generates_by_account.contains_key(&schedule.account_id) {
                let account = self.account_service.get_by_id(&schedule.account_id).await?;
                let enabled = account.is_some_and(|account| account.generates_fees());
                generates_by_account.insert(schedule.account_id.clone(), enabled);
            }
        }
        // FEE-049 — a schedule that cannot be saved stops nothing: it is logged and
        // generation goes on to the next schedule.
        let mut first_failure = None;
        for schedule in schedules {
            let enabled = generates_by_account
                .get(&schedule.account_id)
                .copied()
                .unwrap_or(false);
            if !enabled {
                continue;
            }
            if let Err(error) = self.apply_schedule(&schedule, today).await {
                tracing::error!(
                    target: BACKEND,
                    account_id = %schedule.account_id,
                    asset_id = %schedule.asset_id,
                    err = ?error,
                    "fee generation: schedule not applied, left for the next run"
                );
                first_failure.get_or_insert(error);
            }
        }
        first_failure.map_or(Ok(()), Err)
    }

    /// Generates the due deductions for one active schedule up to `today` (FEE-040–047).
    async fn apply_schedule(
        &self,
        schedule: &FeeSchedule,
        today: Date,
    ) -> Result<(), FeeGenerationError> {
        let start = schedule.start_date;
        let Some(mut boundary) = schedule.frequency.period_end_containing(start) else {
            return Ok(()); // unrepresentable boundary date — skip defensively
        };
        // The last period skipped since the last deduction, which carried the cursor.
        let mut last_skipped: Option<Date> = None;
        let mut failure: Option<FeeGenerationError> = None;
        // FEE-040 — only completed periods (boundary ≤ today, never future-dated).
        while boundary <= today {
            // FEE-045 — stop once the period boundary passes end_date.
            if let Some(end) = schedule.end_date {
                if boundary > end {
                    break;
                }
            }
            let after_cursor = schedule
                .last_applied_period
                .is_none_or(|cursor| boundary > cursor);
            if boundary >= start && after_cursor {
                let result = self
                    .generate(schedule, EntryDate::new(boundary, today))
                    .await;
                let generated = result.is_ok();
                match result {
                    Ok(()) => {}
                    // FEE-070 — nothing is held, or the removal rounds to nothing: skip.
                    Err(FeeGenerationError::Account(AccountError::QuantityNotPositive)) => {
                        tracing::info!(
                            target: BACKEND,
                            account_id = %schedule.account_id,
                            asset_id = %schedule.asset_id,
                            period = %boundary,
                            "fee generation: period skipped, nothing to remove"
                        );
                    }
                    // FEE-044/047 — a backfilled deduction that would oversell: skip.
                    Err(FeeGenerationError::Account(AccountError::CascadingOversell)) => {
                        tracing::info!(
                            target: BACKEND,
                            account_id = %schedule.account_id,
                            asset_id = %schedule.asset_id,
                            period = %boundary,
                            "fee generation: period skipped, its deduction would oversell a later transaction"
                        );
                    }
                    // FEE-049 — the deduction could not be saved: the schedule stops
                    // here, and this period is generated at the next run.
                    Err(
                        unsaved @ (FeeGenerationError::Account(AccountError::DatabaseError)
                        | FeeGenerationError::FeeSchedule(_)),
                    ) => {
                        failure = Some(unsaved);
                        break;
                    }
                    // FEE-047 — any other refusal of the rules (a date they do not
                    // take, a later split left without a position): the period is
                    // skipped and said, and generation goes on.
                    Err(refusal) => {
                        tracing::warn!(
                            target: BACKEND,
                            account_id = %schedule.account_id,
                            asset_id = %schedule.asset_id,
                            period = %boundary,
                            err = ?refusal,
                            "fee generation: period skipped, the rules refuse its deduction"
                        );
                    }
                }
                // FEE-043 — the cursor advances for every processed period: saved with its
                // deduction, or after the loop for the periods skipped since.
                last_skipped = (!generated).then_some(boundary);
            }
            let Some(next) = schedule.frequency.next_period_end(boundary) else {
                break; // unrepresentable next boundary — stop iterating
            };
            boundary = next;
        }

        if let Some(last) = last_skipped {
            self.fee_schedules
                .advance_cursor(&schedule.account_id, &schedule.asset_id, last)
                .await?;
        }
        // FEE-049 — the cursor stands at the last period generated before the failure.
        failure.map_or(Ok(()), Err)
    }

    /// FEE-043 — the deduction of the period ending on `boundary` and the cursor that passes
    /// it, written together or not at all.
    async fn generate(
        &self,
        schedule: &FeeSchedule,
        boundary: EntryDate,
    ) -> Result<(), FeeGenerationError> {
        let (account_id, asset_id) = (&schedule.account_id, &schedule.asset_id);
        let unit_failed = |step: &'static str| {
            move |e: anyhow::Error| {
                tracing::error!(target: BACKEND, step = %step, err = ?e, "fee generation: unit of work");
                AccountError::DatabaseError
            }
        };
        // Judged before the unit of work, which holds the only connection that writes.
        let mut deduction = self
            .account_service
            .prepare_generated_management_fee(
                account_id,
                asset_id.clone(),
                boundary,
                schedule.annual_rate_percent_micros,
                schedule.frequency.periods_per_year(),
                generated_deduction_id(account_id, asset_id, boundary.date()),
            )
            .await?;
        let mut unit = self
            .transactions
            .begin()
            .await
            .map_err(unit_failed("begin"))?;
        self.account_service
            .record_deduction_in(&mut unit, &mut deduction)
            .await?;
        self.fee_schedules
            .advance_cursor_in(&mut unit, account_id, asset_id, boundary.date())
            .await?;
        unit.commit().await.map_err(unit_failed("commit"))?;
        self.account_service.notify_transaction_updated();
        Ok(())
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
