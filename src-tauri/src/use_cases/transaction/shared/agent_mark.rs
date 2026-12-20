//! AGT-044 / AGT-049 — a recording an agent named, marked with the agent and its session;
//! undone when the mark cannot be written, and the refusal says so.

use crate::context::account::{AccountServiceContract, AgentRecording};
use crate::context::asset::AssetServiceContract;
use crate::core::BACKEND;

use super::{seed_cash_for, Recorded, Refusal};

/// AGT-049 — `recorded` marked as the agent's; when the mark cannot be written the
/// recording is cancelled (TRX-034), and the refusal says whether that worked.
pub async fn marked_by_agent(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    recorded: Recorded,
    mark: &AgentRecording,
) -> Result<Recorded, Refusal> {
    let transaction = &recorded.transaction;
    let Err(error) = account_service
        .mark_agent_recording(&transaction.id, mark)
        .await
    else {
        return Ok(recorded);
    };
    tracing::error!(target: BACKEND, transaction = %transaction.id, err = ?error, "agent recording: not marked, undoing it");
    // ACC-061A — the account service refuses an archived account, as a cancel from the
    // window does.
    let undone = match seed_cash_for(
        account_service,
        asset_service,
        &transaction.account_id,
        "cancel_transaction",
    )
    .await
    {
        Ok(()) => {
            account_service
                .cancel_transaction(&transaction.account_id, &transaction.id)
                .await
        }
        Err(error) => Err(error),
    };
    match undone {
        Ok(()) => Err(Refusal {
            code: "NotRecorded".to_string(),
            message: "the recording could not be marked as an agent's, so nothing was recorded: try again".to_string(),
        }),
        Err(error) => {
            tracing::error!(target: BACKEND, transaction = %transaction.id, err = ?error, "agent recording: not marked and not undone");
            Err(Refusal {
                code: "RecordedNotMarked".to_string(),
                message: "the transaction was recorded, but could not be marked as recorded by an agent: tell the owner".to_string(),
            })
        }
    }
}
