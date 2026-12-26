//! A one-off management fee taken in units from a held asset (FEE-020 to FEE-029): recorded
//! from the window, previewed by its resulting quantity, and checked across the account and
//! the asset first (FEE-012).

use crate::context::account::EntryDate;
use std::sync::Arc;

use super::error::{AgentManagementFeeError, ManagementFeeError, ManagementFeeTask};
use crate::context::account::{AccountError, AccountService, ManagementFeeRemoval, Transaction};
use crate::context::asset::{AssetClass, AssetServiceContract};
use crate::context::fee_schedule::FeeScheduleService;
use crate::core::BACKEND;
use crate::use_cases::transaction::shared::holds;

/// FEE-020 — records and previews a one-off management fee on a held asset.
pub struct ManagementFeeUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    fee_schedules: Arc<FeeScheduleService>,
}

impl ManagementFeeUseCase {
    /// Creates a new ManagementFeeUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        fee_schedules: Arc<FeeScheduleService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            fee_schedules,
        }
    }

    /// Records a one-off management fee entered either as a percentage of the holding or
    /// as the quantity the holding should hold after it — exactly one of the two
    /// (FEE-021/028). Refused on an unknown account or asset, one not held and a Cash Asset
    /// (FEE-011).
    pub async fn record_management_fee_entry(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: Option<i64>,
        resulting_quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, ManagementFeeError> {
        self.ensure_management_fee_target(account_id, &asset_id)
            .await?;
        self.account_service
            .record_management_fee_entry(
                account_id,
                asset_id,
                date,
                percent_micros,
                resulting_quantity_micros,
                note,
            )
            .await
            .map_err(ManagementFeeError::Account)
    }

    /// What a one-off management fee entered by its resulting quantity would remove
    /// (FEE-029); same guards and rejections as the recording, writes nothing.
    pub async fn preview_management_fee(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        resulting_quantity_micros: i64,
    ) -> Result<ManagementFeeRemoval, ManagementFeeError> {
        self.ensure_management_fee_target(account_id, &asset_id)
            .await?;
        self.account_service
            .preview_management_fee(account_id, &asset_id, date, resulting_quantity_micros)
            .await
            .map_err(ManagementFeeError::Account)
    }

    /// FEE-012 — the account exists, the asset exists and is not a Cash Asset, and the
    /// asset is currently held (quantity > 0).
    async fn ensure_management_fee_target(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<(), ManagementFeeError> {
        self.account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?
            .ensure_not_archived()?;

        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, err = ?e, "management fee: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => return Err(ManagementFeeTask::AssetNotFound.into()),
            Some(a) if a.class == AssetClass::Cash => {
                return Err(ManagementFeeTask::ManagementFeeOnCashAsset.into())
            }
            Some(_) => {}
        }

        if holds(&self.account_service, account_id, asset_id).await? {
            Ok(())
        } else {
            Err(ManagementFeeTask::AssetNotHeld.into())
        }
    }

    /// AGT-066 — records an agent's fee as the window records one, unless the holding's schedule
    /// already generated the fee of its period (AGT-067).
    pub async fn record_by_agent(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        percent_micros: Option<i64>,
        resulting_quantity_micros: Option<i64>,
        note: Option<String>,
    ) -> Result<Transaction, AgentManagementFeeError> {
        if self
            .generated_on(account_id, &asset_id, date)
            .await
            .map_err(ManagementFeeError::from)?
        {
            return Err(AgentManagementFeeError::GeneratedFeeExists);
        }
        Ok(self
            .record_management_fee_entry(
                account_id,
                asset_id,
                date,
                percent_micros,
                resulting_quantity_micros,
                note,
            )
            .await?)
    }

    /// AGT-066 — whether the holding's schedule generated the fee of `date`'s period, and the
    /// account still holds it.
    async fn generated_on(
        &self,
        account_id: &str,
        asset_id: &str,
        date: EntryDate,
    ) -> Result<bool, AccountError> {
        let deduction = self
            .fee_schedules
            .deduction_id_on(account_id, asset_id, date.date())
            .await
            // Its only failure here is the database's, already logged.
            .map_err(|_| AccountError::DatabaseError)?;
        let Some(id) = deduction else {
            return Ok(false);
        };
        self.account_service
            .get_transaction_by_id(&id)
            .await
            .map(|held| held.is_some())
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
