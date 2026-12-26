use super::error::{WriteOffError, WriteOffTask};
use crate::context::account::EntryDate;
use crate::context::account::{
    AccountError, AccountService, RecordingOp, RecordingPreview, Transaction, WriteOffReason,
};
use crate::context::asset::AssetServiceContract;
use crate::core::logger::BACKEND;
use crate::use_cases::transaction::shared::{ensure_account, told, Previewed};
use std::sync::Arc;

/// Records a write-off: a quantity that leaves a holding without proceeds.
pub struct WriteOffUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
}

impl WriteOffUseCase {
    /// Creates a new WriteOffUseCase.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// Records a write-off of a held asset (WOF-010/020): the asset exists and is not
    /// archived here; the account, the Cash Asset, what is held on the date and the replay
    /// are the account BC's. Returns `WriteOffError`.
    pub async fn record_write_off(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<Transaction, WriteOffError> {
        self.ensure_writable_off(account_id, &asset_id, "record_write_off")
            .await?;
        self.account_service
            .record_write_off(account_id, asset_id, date, quantity, reason, note)
            .await
            .map_err(WriteOffError::Account)
    }

    /// AGT-072 — what recording a write-off would do, nothing written, with its checks.
    pub async fn preview_write_off(
        &self,
        account_id: &str,
        asset_id: String,
        date: EntryDate,
        quantity: i64,
        reason: WriteOffReason,
        note: Option<String>,
    ) -> Result<RecordingPreview, WriteOffError> {
        self.ensure_writable_off(account_id, &asset_id, "preview_write_off")
            .await?;
        let op = RecordingOp::WriteOff {
            asset_id,
            date,
            quantity,
            reason,
            note,
        };
        self.account_service
            .preview_recording(account_id, op)
            .await
            .map_err(WriteOffError::Account)
    }

    /// WOF-010 — the account exists, the asset exists and is not archived.
    async fn ensure_writable_off(
        &self,
        account_id: &str,
        asset_id: &str,
        op: &str,
    ) -> Result<(), WriteOffError> {
        ensure_account(&self.account_service, account_id).await?;
        let asset = self
            .asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, account_id = %account_id, asset_id = %asset_id, op = %op, err = ?e, "ensure_writable_off: get_asset_by_id failed");
                AccountError::DatabaseError
            })?;
        match asset {
            None => Err(WriteOffTask::AssetNotFound.into()),
            Some(asset) if asset.is_archived => Err(WriteOffTask::ArchivedAsset.into()),
            Some(_) => Ok(()),
        }
    }

    /// AGT-072 — `previewed` as it is told: the account on the evening of `date`, without the
    /// recording and with it.
    pub(super) async fn told(
        &self,
        previewed: RecordingPreview,
        account_name: String,
        currency: String,
        date: EntryDate,
    ) -> Result<Previewed, AccountError> {
        told(
            &self.account_service,
            &*self.asset_service,
            previewed,
            account_name,
            currency,
            date.date(),
        )
        .await
    }
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
