use super::error::TransferError;
use super::orchestrator::{AgentTransferError, CashTransferEntry, TransferUseCase};
use crate::context::account::{AccountError, AgentRecording, Transaction, TransferPreview};

impl TransferUseCase {
    /// AGT-065E / AGT-065F — records a cash transfer as `record_cash_transfer` does, both
    /// sides marked with the agent's session in the same write: when they cannot be written,
    /// nothing is (AGT-049).
    pub async fn record_cash_transfer_by_agent(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        entry: CashTransferEntry,
        mark: &AgentRecording,
    ) -> Result<Vec<Transaction>, AgentTransferError> {
        let figures = self
            .cash_figures(from_account_id, to_account_id, entry)
            .await
            .map_err(AgentTransferError::Refused)?;
        for account_id in [from_account_id, to_account_id] {
            self.ensure_cash_asset_of(account_id)
                .await
                .map_err(AgentTransferError::Refused)?;
        }
        self.account_service()
            .record_cash_transfer_by_agent(from_account_id, to_account_id, figures, mark)
            .await
            // A database failure before the write is reported as one during it: either way,
            // nothing was recorded.
            .map_err(|error| match error {
                AccountError::DatabaseError => AgentTransferError::NotRecorded,
                error => AgentTransferError::Refused(error.into()),
            })
    }

    /// AGT-065H — what recording a cash transfer would make of its two accounts, with the
    /// checks and the rate of recording it; nothing written.
    pub async fn preview_cash_transfer_on_accounts(
        &self,
        from_account_id: &str,
        to_account_id: &str,
        entry: CashTransferEntry,
    ) -> Result<TransferPreview, TransferError> {
        let figures = self
            .cash_figures(from_account_id, to_account_id, entry)
            .await?;
        Ok(self
            .account_service()
            .preview_cash_transfer(from_account_id, to_account_id, figures)
            .await?)
    }

    /// AGT-065H — what correcting the cash transfer `transfer_id` would make of its two
    /// accounts, with the checks of correcting it; nothing written.
    pub async fn preview_cash_transfer_correction_on_accounts(
        &self,
        transfer_id: &str,
        entry: CashTransferEntry,
    ) -> Result<TransferPreview, TransferError> {
        let (from, to) = self
            .account_service()
            .cash_transfer_accounts(transfer_id)
            .await?;
        let figures = self.cash_figures(&from, &to, entry).await?;
        Ok(self
            .account_service()
            .preview_cash_transfer_correction(transfer_id, figures)
            .await?)
    }
}
