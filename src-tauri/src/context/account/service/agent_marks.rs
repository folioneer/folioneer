//! What an AI agent recorded, and its marks (AGT-045 to AGT-069).

use super::AccountService;
use crate::context::account::domain::{Account, AccountChange, AgentRecording, SessionRecording};
use crate::context::account::error::AccountError;
use crate::core::logger::BACKEND;
use std::collections::HashMap;
use std::future::Future;

tokio::task_local! {
    /// The mark of what the current work records.
    static MARK: AgentRecording;
}

/// AGT-049 — runs `work`, every transaction it records marked with `mark` in the same write.
pub(crate) async fn marked_by<F: Future>(mark: AgentRecording, work: F) -> F::Output {
    MARK.scope(mark, work).await
}

/// The mark of what the current work records, if an agent asked for it.
pub(super) fn current_mark() -> Option<AgentRecording> {
    MARK.try_with(Clone::clone).ok()
}

/// The transactions `accounts` are about to write for the first time.
pub(super) fn recorded_in(accounts: &[&mut Account]) -> Vec<String> {
    accounts
        .iter()
        .flat_map(|account| account.pending_changes())
        .filter_map(|change| match change {
            AccountChange::TransactionInserted(transaction) => Some(transaction.id.clone()),
            _ => None,
        })
        .collect()
}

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
}
