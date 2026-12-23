//! What an AI agent recorded, and its marks (AGT-045 to AGT-069).

use super::AccountService;
use crate::context::account::domain::{AgentRecording, SessionRecording};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use std::collections::HashMap;

impl AccountService {
    /// AGT-069 — the mark of every account an agent created on this computer, by account id.
    pub async fn agent_creations(&self) -> Result<HashMap<String, AgentRecording>, AccountError> {
        let marks = self.account_repo.agent_creations().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "agent_creations: repository failure");
            AccountError::DatabaseError
        })?;
        Ok(marks.into_iter().collect())
    }

    /// AGT-050 — the mark of a transaction, when an agent recorded it.
    pub async fn agent_recording_of(
        &self,
        transaction_id: &str,
    ) -> Result<Option<AgentRecording>, AccountError> {
        if self.get_transaction_by_id(transaction_id).await?.is_none() {
            return Ok(None);
        }
        self.transaction_repo
            .agent_recording_of(transaction_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, transaction_id = %transaction_id, err = ?e, "agent_recording_of: repository failure");
                AccountError::DatabaseError
            })
    }

    /// AGT-053 — the transactions a session recorded and that still exist, the last recorded first.
    pub async fn recorded_in_session(
        &self,
        session: &str,
    ) -> Result<Vec<SessionRecording>, AccountError> {
        self.transaction_repo
            .recorded_in_session(session)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, err = ?e, "recorded_in_session: repository failure");
                AccountError::DatabaseError
            })
    }

    /// AGT-045 — marks a transaction as recorded by an agent session, and tells the window
    /// the transaction changed.
    pub async fn mark_agent_recording(
        &self,
        transaction_id: &str,
        recording: &AgentRecording,
    ) -> Result<(), AccountError> {
        self.transaction_repo
            .mark_agent_recording(transaction_id, recording)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, transaction_id = %transaction_id, err = ?e, "mark_agent_recording: repository failure");
                AccountError::DatabaseError
            })?;
        self.emit_transaction_updated();
        Ok(())
    }
}
