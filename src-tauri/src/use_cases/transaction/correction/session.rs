//! What a session of an AI agent recorded: read back (AGT-052), and removed whole (AGT-053).

use serde::Serialize;

use super::orchestrator::CorrectionUseCase;
use crate::context::account::{AccountError, Transaction};
use crate::core::BACKEND;

/// What removing everything a session recorded did (AGT-053).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
pub struct SessionRemoval {
    /// How many transactions were removed.
    pub removed: u32,
    /// How many could not be: a later transaction depends on it, or its account is archived.
    pub kept: u32,
}

/// What a session recorded and that still exists (AGT-052).
#[derive(Debug, Clone)]
pub struct SessionRecordings {
    /// How many transactions.
    pub count: u32,
    /// The one recorded last, with its asset's reference.
    pub last: Option<(Transaction, String)>,
}

impl CorrectionUseCase {
    /// AGT-052 — what the session `session` recorded and that still exists: how many
    /// transactions, and the one it recorded last.
    pub async fn recorded_in_session(
        &self,
        session: &str,
    ) -> Result<SessionRecordings, AccountError> {
        let recordings = self.account_service.recorded_in_session(session).await?;
        let count = u32::try_from(recordings.len()).unwrap_or(u32::MAX);
        let Some(newest) = recordings.first() else {
            return Ok(SessionRecordings { count, last: None });
        };
        let last = match self
            .account_service
            .get_transaction_by_id(&newest.transaction_id)
            .await?
        {
            None => None,
            Some(transaction) => {
                let reference = match self
                    .asset_service
                    .get_asset_by_id(&transaction.asset_id)
                    .await
                {
                    Ok(Some(asset)) => asset.reference,
                    Ok(None) => transaction.asset_id.clone(),
                    Err(error) => {
                        tracing::warn!(target: BACKEND, err = ?error, asset = %transaction.asset_id, "recorded_in_session: the asset could not be read");
                        transaction.asset_id.clone()
                    }
                };
                Some((transaction, reference))
            }
        };
        Ok(SessionRecordings { count, last })
    }

    /// AGT-053 — removes every transaction the session `session` recorded and that still
    /// exists, the last recorded first. One that a later transaction depends on is tried again once the
    /// others are gone, and kept when it still cannot go.
    pub async fn remove_recorded_in_session(
        &self,
        session: &str,
    ) -> Result<SessionRemoval, AccountError> {
        let mut left = self.account_service.recorded_in_session(session).await?;
        let mut removed = 0u32;
        loop {
            let before = left.len();
            let mut kept = Vec::new();
            for recording in left {
                match self
                    .cancel_transaction(&recording.account_id, &recording.transaction_id)
                    .await
                {
                    Ok(()) => removed += 1,
                    // Gone already: removed with the transfer or the share exchange it was a
                    // part of (TRF-040, SHX-040), or meanwhile, by the agent or by the owner.
                    Err(
                        AccountError::TransactionNotFound
                        | AccountError::TransferNotFound
                        | AccountError::ShareExchangeNotFound,
                    ) => {
                        if recording.removed_with_its_parts {
                            removed += 1;
                        }
                    }
                    Err(AccountError::DatabaseError) => return Err(AccountError::DatabaseError),
                    Err(refusal) => {
                        tracing::info!(target: BACKEND, transaction = %recording.transaction_id, err = ?refusal, "agent recordings: one kept for now");
                        kept.push(recording);
                    }
                }
            }
            left = kept;
            // A pass that removed nothing will not do better: what is left depends on
            // transactions the session did not record.
            if left.is_empty() || left.len() == before {
                break;
            }
        }
        Ok(SessionRemoval {
            removed,
            kept: u32::try_from(left.len()).unwrap_or(u32::MAX),
        })
    }
}
