use super::error::FeeGenerationError;
use crate::context::account::{
    generated_deduction_id, AccountError, AccountServiceContract, FeeSchedule,
};
use crate::core::logger::BACKEND;
use chrono::NaiveDate;
use std::collections::HashMap;
use std::sync::Arc;

/// Orchestrates periodic management fee deduction across all active fee schedules
/// (FEE-040 — lazy catch-up generation).
pub struct FeeGenerationOrchestrator {
    account_service: Arc<dyn AccountServiceContract>,
}

impl FeeGenerationOrchestrator {
    /// Creates a new orchestrator.
    pub fn new(account_service: Arc<dyn AccountServiceContract>) -> Self {
        Self { account_service }
    }

    /// Applies all due management fee deductions across every active fee schedule
    /// (FEE-040/041/042/043/044/045/047). Each due period is recorded through
    /// `AccountService::record_generated_management_fee`, which gives the sequential
    /// per-period reduction and the oversell guard.
    pub async fn apply_due_fee_deductions(&self) -> Result<(), FeeGenerationError> {
        let today = chrono::Local::now().date_naive();
        let schedules = self.account_service.list_active_fee_schedules().await?;
        // FEE-078 — schedules of accounts with management fees disabled are
        // paused: skipped without advancing the cursor, so re-enabling
        // backfills the paused periods on the next run. Each account is loaded
        // once, not once per schedule.
        let mut management_fees_enabled_by_account: HashMap<String, bool> = HashMap::new();
        // reviewer-backend FP: the Entry API would hold the map borrow across
        // the get_by_id await; contains_key + insert is clearer here (2026-07-05).
        for schedule in &schedules {
            if !management_fees_enabled_by_account.contains_key(&schedule.account_id) {
                let account = self.account_service.get_by_id(&schedule.account_id).await?;
                let enabled = account.is_some_and(|account| account.management_fees_enabled);
                management_fees_enabled_by_account.insert(schedule.account_id.clone(), enabled);
            }
        }
        // FEE-049 — a schedule that cannot be saved stops nothing: it is logged and
        // generation goes on to the next schedule.
        let mut first_failure = None;
        for schedule in schedules {
            let enabled = management_fees_enabled_by_account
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
        today: NaiveDate,
    ) -> Result<(), FeeGenerationError> {
        let Ok(start) = NaiveDate::parse_from_str(&schedule.start_date, "%Y-%m-%d") else {
            // FEE-079 — a start date that is no date: nothing can be due.
            tracing::warn!(
                target: BACKEND,
                account_id = %schedule.account_id,
                asset_id = %schedule.asset_id,
                start_date = %schedule.start_date,
                "fee generation: schedule not run, its start date is no date"
            );
            return Ok(());
        };
        let cursor = schedule
            .last_applied_period
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let end = schedule
            .end_date
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let Some(mut boundary) = schedule.frequency.period_end_containing(start) else {
            return Ok(()); // unrepresentable boundary date — skip defensively
        };
        // The last period skipped since the last deduction, which carried the cursor.
        let mut last_skipped: Option<NaiveDate> = None;
        let mut failure: Option<AccountError> = None;
        // FEE-040 — only completed periods (boundary ≤ today, never future-dated).
        while boundary <= today {
            // FEE-045 — stop once the period boundary passes end_date.
            if let Some(end) = end {
                if boundary > end {
                    break;
                }
            }
            let after_cursor = cursor.is_none_or(|c| boundary > c);
            if boundary >= start && after_cursor {
                let dated = boundary.format("%Y-%m-%d").to_string();
                let deduction_id =
                    generated_deduction_id(&schedule.account_id, &schedule.asset_id, &dated);
                let result = self
                    .account_service
                    .record_generated_management_fee(
                        &schedule.account_id,
                        schedule.asset_id.clone(),
                        dated,
                        schedule.annual_rate_percent_micros,
                        schedule.frequency.periods_per_year(),
                        deduction_id,
                    )
                    .await;
                let generated = result.is_ok();
                match result {
                    Ok(_) => {}
                    // FEE-070 — nothing is held, or the removal rounds to nothing: skip.
                    Err(AccountError::QuantityNotPositive) => {
                        tracing::info!(
                            target: BACKEND,
                            account_id = %schedule.account_id,
                            asset_id = %schedule.asset_id,
                            period = %boundary,
                            "fee generation: period skipped, nothing to remove"
                        );
                    }
                    // FEE-044/047 — a backfilled deduction that would oversell: skip.
                    Err(AccountError::CascadingOversell) => {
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
                    Err(AccountError::DatabaseError) => {
                        failure = Some(AccountError::DatabaseError);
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
            self.account_service
                .advance_fee_schedule_cursor(
                    &schedule.account_id,
                    &schedule.asset_id,
                    last.format("%Y-%m-%d").to_string(),
                )
                .await?;
        }
        // FEE-049 — the cursor stands at the last period generated before the failure.
        failure.map_or(Ok(()), |error| Err(error.into()))
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
