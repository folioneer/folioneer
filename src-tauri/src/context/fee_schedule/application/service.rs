//! FEE-030 to FEE-064 — the fee schedules created, changed, deleted and read, and the cursor of
//! the periods each has charged. Whether the account takes a schedule is the use case's check.

use std::sync::Arc;

use jiff::civil::Date;
use tracing::info;

use crate::context::fee_schedule::domain::{
    generated_deduction_id, FeeCatchUpPosition, FeeCatchUpRepository, FeeFrequency, FeeSchedule,
    FeeScheduleRepository,
};
use crate::context::fee_schedule::error::FeeScheduleError;
use crate::core::{logger::BACKEND, Event, SideEffectEventBus};
use crate::shared::infrastructure::uow::UnitOfWork;

/// The fee schedules of the portfolio's holdings, and their cursors. It knows no account: a use
/// case checks that the account is within reach (PFL-051B) before it asks.
pub struct FeeScheduleService {
    schedules: Box<dyn FeeScheduleRepository>,
    cursors: Box<dyn FeeCatchUpRepository>,
    event_bus: Option<Arc<SideEffectEventBus>>,
}

fn database(what: &str, e: anyhow::Error) -> FeeScheduleError {
    tracing::error!(target: BACKEND, operation = what, err = ?e, "fee schedules: repository failure");
    FeeScheduleError::DatabaseError
}

impl FeeScheduleService {
    /// The service over the schedules' and the cursors' storage.
    pub fn new(
        schedules: Box<dyn FeeScheduleRepository>,
        cursors: Box<dyn FeeCatchUpRepository>,
    ) -> Self {
        Self {
            schedules,
            cursors,
            event_bus: None,
        }
    }

    /// The service publishing `FeeScheduleUpdated` (FEE-064).
    pub fn with_event_bus(mut self, bus: Arc<SideEffectEventBus>) -> Self {
        self.event_bus = Some(bus);
        self
    }

    fn signal(&self) {
        if let Some(bus) = &self.event_bus {
            bus.publish(Event::FeeScheduleUpdated);
        }
    }

    /// Creates the schedule of the (account, asset) pair (FEE-030), one at most (FEE-031), its
    /// rate and its dates valid (FEE-032).
    pub async fn create(
        &self,
        account_id: &str,
        asset_id: String,
        annual_rate_percent_micros: i64,
        frequency: FeeFrequency,
        start_date: Date,
        end_date: Option<Date>,
    ) -> Result<FeeSchedule, FeeScheduleError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "create_fee_schedule");
        if self.of_holding(account_id, &asset_id).await?.is_some() {
            return Err(FeeScheduleError::ScheduleAlreadyExists);
        }
        let schedule = FeeSchedule::new(
            account_id.to_string(),
            asset_id,
            annual_rate_percent_micros,
            frequency,
            start_date,
            end_date,
        )?;
        self.schedules
            .insert(&schedule)
            .await
            .map_err(|e| database("create", e))?;
        self.signal();
        Ok(schedule)
    }

    /// Changes the rate, the end date and the active flag of an existing schedule (FEE-060).
    /// `today` is the day a reactivation resumes from (FEE-061).
    pub async fn update(
        &self,
        account_id: &str,
        asset_id: &str,
        annual_rate_percent_micros: i64,
        end_date: Option<Date>,
        active: bool,
        today: Date,
    ) -> Result<FeeSchedule, FeeScheduleError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "update_fee_schedule");
        let existing = self
            .of_holding(account_id, asset_id)
            .await?
            .ok_or(FeeScheduleError::ScheduleNotFound)?;
        let reactivated = !existing.active && active;
        let mut schedule = existing.update_from(annual_rate_percent_micros, end_date, active)?;
        if reactivated {
            // FEE-061 — the cursor moves before the schedule is saved as active: a failure
            // between the two writes leaves a paused schedule, never an active one that
            // would charge the pause.
            if let Some(boundary) = schedule.cursor_resuming_on(today) {
                self.advance_cursor(account_id, asset_id, boundary).await?;
                schedule.last_applied_period = Some(boundary);
            }
        }
        self.schedules
            .update(&schedule)
            .await
            .map_err(|e| database("update", e))?;
        self.signal();
        Ok(schedule)
    }

    /// Deletes the schedule of the (account, asset) pair; silent without one (FEE-062).
    pub async fn delete(&self, account_id: &str, asset_id: &str) -> Result<(), FeeScheduleError> {
        info!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, "delete_fee_schedule");
        self.schedules
            .delete_by_account_asset(account_id, asset_id)
            .await
            .map_err(|e| database("delete", e))?;
        self.signal();
        Ok(())
    }

    /// The schedule of the (account, asset) pair, if any (FEE-030).
    pub async fn of_holding(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeSchedule>, FeeScheduleError> {
        self.schedules
            .get_by_account_asset(account_id, asset_id)
            .await
            .map_err(|e| database("of_holding", e))
    }

    /// Every active schedule, across all accounts (FEE-040).
    pub async fn active(&self) -> Result<Vec<FeeSchedule>, FeeScheduleError> {
        self.schedules
            .get_all_active()
            .await
            .map_err(|e| database("active", e))
    }

    /// The active schedules of one account (FEE-074).
    pub async fn active_of_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<FeeSchedule>, FeeScheduleError> {
        self.schedules
            .get_active_by_account(account_id)
            .await
            .map_err(|e| database("active_of_account", e))
    }

    /// How many schedules the account has, those not active included (ACC-020).
    pub(crate) async fn count_of_account(&self, account_id: &str) -> Result<u32, FeeScheduleError> {
        self.schedules
            .count_by_account(account_id)
            .await
            .map_err(|e| database("count_of_account", e))
    }

    /// AGT-066 — the identity the pair's schedule gives the deduction of the period `date`
    /// falls in (FEE-042, FEE-048); none without a schedule.
    pub async fn deduction_id_on(
        &self,
        account_id: &str,
        asset_id: &str,
        date: Date,
    ) -> Result<Option<String>, FeeScheduleError> {
        let schedule = self.of_holding(account_id, asset_id).await?;
        Ok(schedule
            .and_then(|schedule| schedule.frequency.period_end_containing(date))
            .map(|boundary| generated_deduction_id(account_id, asset_id, boundary)))
    }

    /// Moves the pair's cursor to `last_applied_period`, never backwards (FEE-043).
    pub async fn advance_cursor(
        &self,
        account_id: &str,
        asset_id: &str,
        last_applied_period: Date,
    ) -> Result<(), FeeScheduleError> {
        self.cursors
            .upsert(position(account_id, asset_id, last_applied_period))
            .await
            .map_err(|e| database("advance_cursor", e))?;
        Ok(())
    }

    /// FEE-043 — `advance_cursor` inside `unit`, committed with the deduction of the period.
    pub async fn advance_cursor_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
        asset_id: &str,
        last_applied_period: Date,
    ) -> Result<(), FeeScheduleError> {
        self.cursors
            .upsert_in(unit, position(account_id, asset_id, last_applied_period))
            .await
            .map_err(|e| database("advance_cursor_in", e))
    }

    /// ACC-006A — deletes every schedule and cursor of the account inside `unit`.
    pub async fn delete_all_of_account_in(
        &self,
        unit: &mut UnitOfWork,
        account_id: &str,
    ) -> Result<(), FeeScheduleError> {
        self.schedules
            .delete_all_of_account_in(unit, account_id)
            .await
            .map_err(|e| database("delete_all_of_account_in: schedules", e))?;
        self.cursors
            .delete_all_of_account_in(unit, account_id)
            .await
            .map_err(|e| database("delete_all_of_account_in: cursors", e))
    }
}

fn position(account_id: &str, asset_id: &str, last_applied_period: Date) -> FeeCatchUpPosition {
    FeeCatchUpPosition {
        account_id: account_id.to_string(),
        asset_id: asset_id.to_string(),
        last_applied_period,
    }
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
