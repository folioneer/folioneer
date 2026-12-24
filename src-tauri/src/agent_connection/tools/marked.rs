//! AGT-044 / AGT-049 — a recording an agent named, through the rules of the window and
//! marked with the agent and its session.

use jiff::civil::Date;
use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{marked_by, AgentRecording, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::transaction::holding_transaction::Recording;
use crate::use_cases::transaction::shared::{not_recorded, Recorded, Refusal as RecordingRefusal};

use super::{
    as_json, portfolio_unreadable, session_limit_reached, spawn_until_recorded, today, AgentTools,
    Granted, Refusal,
};

impl AgentTools {
    /// AGT-044 / AGT-045 — records through the rules of the window, marked with the agent
    /// and its session. The refusals are the recording's own (CLI-011, CLI-012).
    pub(super) async fn record(
        &self,
        granted: &Granted,
        recording: Recording,
    ) -> Result<Value, Refusal> {
        let recorder = Arc::clone(&self.recorder);
        self.record_marked(granted, move |today| async move {
            recorder.record_named(recording, today).await
        })
        .await
    }

    /// AGT-044 / AGT-049 — `run` records under the agent's mark, both written as one, to its
    /// end whatever becomes of the connection; the session's limits and counts as `record`
    /// keeps them.
    pub(super) async fn record_marked<F, Fut>(
        &self,
        granted: &Granted,
        run: F,
    ) -> Result<Value, Refusal>
    where
        F: FnOnce(Date) -> Fut,
        Fut: std::future::Future<Output = Result<Recorded, RecordingRefusal>> + Send + 'static,
    {
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        let today = today();
        let mark = AgentRecording {
            agent: granted.client.clone(),
            session: granted.key.clone(),
            session_started_at: granted.started_at.clone(),
        };
        let outcome = spawn_until_recorded(marked_by(mark, run(today)))
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent recording: the task ended early");
            portfolio_unreadable()
        })?;
        let recorded = outcome.map_err(|refusal| {
            // A recording writes last: a database that failed it wrote nothing.
            let refusal = match refusal.code.as_str() {
                "DatabaseError" => not_recorded(),
                _ => refusal,
            };
            Refusal {
                code: refusal.code,
                message: refusal.message,
            }
        })?;
        granted.count_marked_transaction();
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, transaction = %recorded.transaction.id, kind = %recorded.transaction.transaction_type, "agent recording");
        as_json(&serde_json::json!({
            "status": "recorded",
            "transaction": TransactionView::from(&*recorded.transaction),
            "account": recorded.account_name,
            "currency": recorded.currency,
            "asset": recorded.asset_reference,
            "zero_cost": recorded.zero_cost,
        }))
    }
}
