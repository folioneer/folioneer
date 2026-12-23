use std::sync::Arc;

use jiff::civil::Date;

use super::error::FeeScheduleCommandError;
use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::fee_schedule::{
    FeeFrequency, FeeSchedule, FeeScheduleError, FeeScheduleService,
};

/// The fee schedule of a holding, written once its account allows it.
pub struct FeeScheduleUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    fee_schedules: Arc<FeeScheduleService>,
}

impl FeeScheduleUseCase {
    /// Creates a new FeeScheduleUseCase.
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        fee_schedules: Arc<FeeScheduleService>,
    ) -> Self {
        Self {
            account_service,
            fee_schedules,
        }
    }

    /// Creates the recurring schedule of a holding (FEE-030), its account not archived
    /// (ACC-061) and its management fees enabled (FEE-077).
    pub async fn create_fee_schedule(
        &self,
        account_id: &str,
        asset_id: String,
        annual_rate_percent_micros: i64,
        frequency: FeeFrequency,
        start_date: Date,
        end_date: Option<Date>,
    ) -> Result<FeeSchedule, FeeScheduleCommandError> {
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;
        account.ensure_not_archived()?;
        account.ensure_management_fees_enabled()?;
        Ok(self
            .fee_schedules
            .create(
                account_id,
                asset_id,
                annual_rate_percent_micros,
                frequency,
                start_date,
                end_date,
            )
            .await?)
    }

    /// Changes a schedule (FEE-060, FEE-061), refused in an archived account (ACC-061); one of
    /// an account out of reach is not found (PFL-051B).
    pub async fn update_fee_schedule(
        &self,
        account_id: &str,
        asset_id: &str,
        annual_rate_percent_micros: i64,
        end_date: Option<Date>,
        active: bool,
        today: Date,
    ) -> Result<FeeSchedule, FeeScheduleCommandError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or(FeeScheduleError::ScheduleNotFound)?
            .ensure_not_archived()?;
        Ok(self
            .fee_schedules
            .update(
                account_id,
                asset_id,
                annual_rate_percent_micros,
                end_date,
                active,
                today,
            )
            .await?)
    }

    /// Deletes a schedule (FEE-062), refused in an archived account (ACC-061); silent without
    /// one, or for an account out of reach (PFL-051B).
    pub async fn delete_fee_schedule(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), FeeScheduleCommandError> {
        let Some(account) = self.account_service.get_by_id(account_id).await? else {
            return Ok(());
        };
        account.ensure_not_archived()?;
        Ok(self.fee_schedules.delete(account_id, asset_id).await?)
    }

    /// The schedule of a holding, if any (FEE-030); none for an account out of reach
    /// (PFL-051B).
    pub async fn get_fee_schedule(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeSchedule>, FeeScheduleCommandError> {
        if self.account_service.get_by_id(account_id).await?.is_none() {
            return Ok(None);
        }
        Ok(self.fee_schedules.of_holding(account_id, asset_id).await?)
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
