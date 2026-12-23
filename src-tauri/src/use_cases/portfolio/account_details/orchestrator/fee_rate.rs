//! FEE-074 — the annual rate each holding of an account shows, from its active fee schedule.

use std::collections::HashMap;
use std::sync::Arc;

use super::AccountDetailsUseCase;
use crate::context::account::AccountError;
use crate::context::fee_schedule::FeeScheduleService;

impl AccountDetailsUseCase {
    /// The use case showing the rate of the holdings' fee schedules (FEE-074).
    pub fn with_fee_schedules(mut self, fee_schedules: Arc<FeeScheduleService>) -> Self {
        self.fee_schedules = Some(fee_schedules);
        self
    }

    /// The annual rate of each asset of the account with an active schedule, in micro-percent;
    /// none for a use case built without the schedules.
    pub(super) async fn fee_rates_of(
        &self,
        account_id: &str,
    ) -> Result<HashMap<String, i64>, AccountError> {
        let Some(fee_schedules) = self.fee_schedules.as_deref() else {
            return Ok(HashMap::new());
        };
        Ok(fee_schedules
            .active_of_account(account_id)
            .await
            // Its only failure here is the database's, already logged.
            .map_err(|_| AccountError::DatabaseError)?
            .into_iter()
            .map(|schedule| (schedule.asset_id, schedule.annual_rate_percent_micros))
            .collect())
    }
}
