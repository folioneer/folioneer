//! AGT-050 / AGT-055 — what `correct_recording` is asked: the transaction, what changes, and
//! the cash transfer it is a side of.

use serde_json::Value;

use crate::context::account::WriteOffReason;
use crate::use_cases::transaction::correction::{agent_recording, Change};

use super::owner_requests::change_of;
use super::{text, write_off_reason, AgentTools, Refusal};

/// A correction of a transaction an AI agent recorded, which gives something to change.
pub(super) struct CorrectionAsked {
    pub(super) transaction_id: String,
    /// AGT-065G — the cash transfer the transaction is a side of, if it is one.
    pub(super) cash_transfer: Option<String>,
    pub(super) change: Change,
    /// A write-off's reason (WOF-030).
    pub(super) reason: Option<WriteOffReason>,
}

impl AgentTools {
    /// AGT-055 — the correction `arguments` ask for; one that gives nothing to change is
    /// refused after AGT-051, once the transaction is known to be an agent's.
    pub(super) async fn correction_asked(
        &self,
        arguments: &Value,
    ) -> Result<CorrectionAsked, Refusal> {
        let transaction_id = text(arguments, "transaction")?.to_string();
        let change = change_of(arguments)?;
        let reason = match arguments.get("reason") {
            None | Some(Value::Null) => None,
            Some(_) => Some(write_off_reason(arguments)?),
        };
        let recorded = agent_recording(&self.correction, &transaction_id).await?;
        if change == Change::default() && reason.is_none() {
            return Err(Refusal {
                code: "MissingArgument".to_string(),
                message: "nothing to correct: give what changes".to_string(),
            });
        }
        let is_cash_transfer = recorded.is_cash_transfer_side();
        Ok(CorrectionAsked {
            transaction_id,
            cash_transfer: recorded.transfer_id.filter(|_| is_cash_transfer),
            change,
            reason,
        })
    }
}
