//! AGT-063A / AGT-065D — a fraction sold for cash an agent records: with the split or the
//! free shares that left it (FRA-024), or on its own (FRA-010, FRA-013).

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{AgentRecording, FractionPart, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::transaction::holding_transaction::{FractionByName, Recording};

use super::share_exchange::fraction_shown;
use super::{
    amount, as_json, note, optional_text, portfolio_unreadable, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

impl AgentTools {
    /// AGT-063A — free shares or a split, `recording`, recorded with `fraction`: both lines
    /// in one write, each marked and counted (AGT-045, AGT-047, AGT-049).
    pub(super) async fn record_with_fraction(
        &self,
        granted: &Granted,
        recording: Recording,
        fraction: FractionPart,
    ) -> Result<Value, Refusal> {
        if !granted.may_record(2) {
            return Err(session_limit_reached());
        }
        let mark = mark_of(granted);
        let recorder = Arc::clone(&self.recorder);
        let today = today();
        // AGT-049 — once started, the lines and their marks run to their end.
        let recorded = crate::agent_connection::under_way::spawn_until_recorded(async move {
            recorder
                .record_with_fraction_named_by_agent(recording, fraction, &today, &mark)
                .await
        })
        .await
        .map_err(ended_early)?
        .map_err(refused)?;
        for _ in &recorded.lines {
            granted.count_marked_transaction();
        }
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, lines = recorded.lines.len(), "agent recorded an operation with its fraction");
        as_json(&serde_json::json!({
            "status": "recorded",
            "transactions": recorded.lines.iter().map(TransactionView::from).collect::<Vec<_>>(),
            "account": recorded.account_name,
            "currency": recorded.currency,
            "asset": recorded.asset_reference,
        }))
    }

    /// AGT-072 — what `record_with_fraction` would record, nothing written: the Fraction.
    pub(super) async fn preview_with_fraction(
        &self,
        recording: Recording,
        fraction: FractionPart,
    ) -> Result<Value, Refusal> {
        let (view, found) = self
            .recorder
            .preview_with_fraction_named(recording, fraction, &today())
            .await
            .map_err(refused)?;
        as_json(&serde_json::json!({
            "status": "previewed",
            "fraction": fraction_shown(&view),
            "account": found.account_name,
            "currency": found.currency,
            "asset": found.asset_reference,
        }))
    }

    /// AGT-065D — a Fraction on its own, marked and counted as a recording (AGT-045).
    pub(super) async fn record_fraction(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let typed = fraction_by_name(arguments)?;
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        let mark = mark_of(granted);
        let recorder = Arc::clone(&self.recorder);
        let today = today();
        let recorded = crate::agent_connection::under_way::spawn_until_recorded(async move {
            recorder
                .record_fraction_named_by_agent(typed, &today, &mark)
                .await
        })
        .await
        .map_err(ended_early)?
        .map_err(refused)?;
        granted.count_marked_transaction();
        self.tell_recordings(granted).await;
        as_json(&serde_json::json!({
            "status": "recorded",
            "transaction": TransactionView::from(&*recorded.transaction),
            "account": recorded.account_name,
            "currency": recorded.currency,
            "asset": recorded.asset_reference,
        }))
    }

    /// AGT-072 — what `record_fraction` would record, nothing written.
    pub(super) async fn preview_fraction(&self, arguments: &Value) -> Result<Value, Refusal> {
        let (view, found) = self
            .recorder
            .preview_fraction_named(fraction_by_name(arguments)?, &today())
            .await
            .map_err(refused)?;
        as_json(&serde_json::json!({
            "status": "previewed",
            "fraction": fraction_shown(&view),
            "account": found.account_name,
            "currency": found.currency,
            "asset": found.asset_reference,
        }))
    }
}

/// AGT-049 — a recording's task that ended before its write did.
fn ended_early(error: impl std::fmt::Debug) -> Refusal {
    tracing::error!(target: BACKEND, err = ?error, "agent fraction: the task ended early");
    portfolio_unreadable()
}

/// AGT-045 — the mark an agent's recording carries.
fn mark_of(granted: &Granted) -> AgentRecording {
    AgentRecording {
        agent: granted.client.clone(),
        session: granted.key.clone(),
        session_started_at: granted.started_at.clone(),
    }
}

fn refused(refusal: crate::use_cases::transaction::holding_transaction::Refusal) -> Refusal {
    Refusal {
        code: refusal.code,
        message: refusal.message,
    }
}

/// AGT-065D — a Fraction as `record_fraction` reads it.
fn fraction_by_name(arguments: &Value) -> Result<FractionByName, Refusal> {
    Ok(FractionByName {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_text(arguments, "date")?,
        quantity: required_quantity(arguments, "quantity")?,
        cash: amount(arguments, "cash")?,
        operation_group_id: optional_text(arguments, "operation_group_id")?,
        operation_id: optional_text(arguments, "operation_id")?,
        note: note(arguments)?,
    })
}
