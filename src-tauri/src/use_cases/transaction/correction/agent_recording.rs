//! What an agent corrects, removes and previews of a transaction an agent recorded (AGT-050,
//! AGT-073), through the rules of the window, the refusal worded for whoever asked.

use super::change::{change_fields, Change};
use super::orchestrator::{CorrectionUseCase, TRANSACTION_ID_LENGTH};
use crate::context::account::{AccountError, Transaction, TransactionType, WriteOffReason};
use crate::core::BACKEND;
use crate::use_cases::transaction::shared::{
    corrected_exchange_rate, refusal_from_account, told, Previewed, Refusal,
};

/// AGT-051 — what an agent reads for a transaction it may not touch. One sentence for a
/// transaction that does not exist and one the owner typed: the refusal says nothing of what
/// exists (AGT-042).
fn not_its_recording() -> Refusal {
    Refusal {
        code: "NotYourRecording".to_string(),
        message: "no agent recorded this transaction: an agent changes only what an agent recorded, and asks the owner for the rest with request_removal, request_change or request_transfer_replacement".to_string(),
    }
}

impl CorrectionUseCase {
    /// AGT-051 / AGT-093 — the transaction `transaction_id` when an agent recorded it,
    /// whichever session; a refusal otherwise.
    pub async fn recorded_by_an_agent(&self, transaction_id: &str) -> Result<Transaction, Refusal> {
        // An id is a uuid: anything longer is no transaction, and is not looked up.
        if transaction_id.len() > TRANSACTION_ID_LENGTH {
            return Err(not_its_recording());
        }
        let mark = self
            .account_service
            .agent_recording_of(transaction_id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        if mark.is_none() {
            return Err(not_its_recording());
        }
        // AGT-101 — a transaction of another profile's account is none to the session.
        self.account_service
            .get_transaction_by_id(transaction_id)
            .await
            .map_err(|error| refusal_from_account(&error))?
            .ok_or_else(not_its_recording)
    }

    /// AGT-050 — an agent cancels a transaction an agent recorded, through the rules of the
    /// window.
    pub async fn cancel_recorded_by_agent(
        &self,
        transaction_id: &str,
    ) -> Result<Transaction, Refusal> {
        let transaction = self.recorded_by_an_agent(transaction_id).await?;
        self.cancel_transaction(&transaction.account_id, &transaction.id)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        Ok(transaction)
    }

    /// AGT-050 — an agent corrects a transaction an agent recorded, whatever its type,
    /// through the correction the window calls for it (TRX-031; WOF-030 for a write-off,
    /// whose reason it alone takes): what `change` gives replaces what was recorded.
    pub async fn correct_recorded_by_agent(
        &self,
        transaction_id: &str,
        change: Change,
        reason: Option<WriteOffReason>,
    ) -> Result<Transaction, Refusal> {
        let recorded = self.recorded_by_an_agent(transaction_id).await?;
        // AGT-065A — a part of a transfer is corrected with its transfer, never alone (TRF-031).
        if recorded.is_transfer_part() {
            return Err(refusal_from_account(&AccountError::PartOfTransfer));
        }
        // AGT-065B — likewise a part of a share exchange (SHX-031).
        if recorded.is_share_exchange_part() {
            return Err(refusal_from_account(&AccountError::PartOfShareExchange));
        }
        let fields = change_fields(&recorded, &change, reason, true)?;
        let corrected = if recorded.transaction_type == TransactionType::WriteOff {
            // A stored write-off always carries its reason (WOF entity): one without is a
            // portfolio that cannot be read as written.
            let reason = reason.or(recorded.write_off_reason).ok_or_else(|| {
                tracing::error!(target: BACKEND, transaction = %recorded.id, "agent correcting: a write-off without its reason");
                refusal_from_account(&AccountError::DatabaseError)
            })?;
            self.correct_write_off(
                &recorded.account_id,
                &recorded.id,
                fields.date,
                fields.quantity,
                reason,
                fields.note,
            )
            .await
        } else {
            self.correct_transaction(
                &recorded.account_id,
                &recorded.id,
                fields.date,
                fields.quantity,
                fields.unit_price,
                fields.exchange_rate,
                fields.fees,
                fields.total,
                fields.note,
            )
            .await
        };
        corrected.map_err(|error| refusal_from_account(&error))
    }

    /// AGT-073 — what `correct_recorded_by_agent` would do, nothing written: the same
    /// refusals, and the account on the evening of the corrected date without the
    /// correction and with it.
    pub async fn preview_correction_by_agent(
        &self,
        transaction_id: &str,
        change: Change,
        reason: Option<WriteOffReason>,
    ) -> Result<Previewed, Refusal> {
        let recorded = self.recorded_by_an_agent(transaction_id).await?;
        // AGT-065A — a part of a transfer is corrected with its transfer, never alone (TRF-031).
        if recorded.is_transfer_part() {
            return Err(refusal_from_account(&AccountError::PartOfTransfer));
        }
        // AGT-065B — likewise a part of a share exchange (SHX-031).
        if recorded.is_share_exchange_part() {
            return Err(refusal_from_account(&AccountError::PartOfShareExchange));
        }
        let fields = change_fields(&recorded, &change, reason, true)?;
        // Read for its name and currency only: the preview loads the account again, and its
        // own load decides what the correction makes of it.
        let account = self
            .account_service
            .get_by_id(&recorded.account_id)
            .await
            .map_err(|error| refusal_from_account(&error))?
            .ok_or_else(|| {
                refusal_from_account(&AccountError::AccountNotFound {
                    account_id: recorded.account_id.clone(),
                })
            })?;
        let date = fields.date;
        // TRX-014 / TRX-015 — previewed as the correction would refuse it.
        let exchange_rate = corrected_exchange_rate(
            &self.account_service,
            &*self.asset_service,
            &recorded.id,
            (fields.quantity, fields.total, fields.exchange_rate),
        )
        .await
        .map_err(|error| refusal_from_account(&error))?;
        let mut previewed = self
            .account_service
            .preview_correction(
                &recorded.account_id,
                &recorded.id,
                fields.date,
                fields.quantity,
                fields.unit_price,
                exchange_rate,
                fields.fees,
                fields.total,
                fields.note,
            )
            .await
            .map_err(|error| refusal_from_account(&error))?;
        // WOF-030 — the reason moves no figure: the write-off shows the one it would carry.
        if reason.is_some() {
            previewed.transaction.write_off_reason = reason;
        }
        Ok(told(
            &self.account_service,
            &*self.asset_service,
            previewed,
            account.name,
            account.currency,
            date,
        )
        .await?)
    }
}
