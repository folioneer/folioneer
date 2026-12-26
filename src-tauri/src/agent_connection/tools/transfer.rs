//! AGT-065A — a transfer an agent records: a holding moved from one account to another at
//! its cost (TRF), through the window's transfer and marked part by part.

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{AgentRecording, TransactionView, TransferPreview};
use crate::core::BACKEND;
use crate::use_cases::transaction::shared::{account_as_of, refusal_from_account};
use crate::use_cases::transaction::transfer::{
    preview_named_transfer, record_named_transfer, NamedTransfer, TransferByName,
};

use super::{
    as_json, figure, note, optional_date, portfolio_unreadable, quantity, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

impl AgentTools {
    /// AGT-065A — records a transfer through the window's transfer (TRF-010 to TRF-022), each
    /// part marked with the agent and its session (AGT-045).
    pub(super) async fn record_transfer(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        let typed = transfer_of(arguments)?;
        // AGT-065A — each part takes a place of the limit: the two sides and a fee in kind.
        let part_count = if typed
            .received
            .is_some_and(|received| received < typed.quantity)
        {
            3
        } else {
            2
        };
        if !granted.may_record(part_count) {
            return Err(session_limit_reached());
        }
        let mark = marked_by(granted);
        let (by_name, transfer) = (Arc::clone(&self.by_name), Arc::clone(&self.transfer));
        // AGT-049 — once started, the transfer and its marks run to their end, whatever
        // becomes of the connection that asked.
        let outcome = crate::agent_connection::under_way::spawn_until_recorded(async move {
            record_named_transfer(&by_name, &transfer, typed, today(), &mark).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent transfer: the task ended early");
            portfolio_unreadable()
        })?;
        let NamedTransfer {
            outcome: parts,
            sending,
            receiving,
            asset_reference,
            ..
        } = outcome?;
        for _ in &parts {
            granted.count_marked_transaction();
        }
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, parts = parts.len(), "agent recorded a transfer");
        as_json(&serde_json::json!({
            "status": "recorded",
            "transactions": parts.iter().map(TransactionView::from).collect::<Vec<_>>(),
            "from": sending.account_name,
            "from_currency": sending.currency,
            "to": receiving.account_name,
            "to_currency": receiving.currency,
            "asset": asset_reference,
        }))
    }

    /// AGT-072 — what `record_transfer` would do, nothing written: the parts with no id and
    /// each account on the evening of the date without the transfer and with it.
    pub(super) async fn preview_transfer(&self, arguments: &Value) -> Result<Value, Refusal> {
        let typed = transfer_of(arguments)?;
        let previewed =
            preview_named_transfer(&self.by_name, &self.transfer, typed, today()).await?;
        let asset = previewed.asset_reference.clone();
        let mut answer = previewed_on_both(self, previewed, false).await?;
        if let (Some(answer), Some(asset)) = (answer.as_object_mut(), asset) {
            answer.insert("asset".to_string(), Value::String(asset));
        }
        Ok(answer)
    }
}

/// AGT-045 — the mark of what the session `granted` records.
pub(super) fn marked_by(granted: &Granted) -> AgentRecording {
    AgentRecording {
        agent: granted.client.clone(),
        session: granted.key.clone(),
        session_started_at: granted.started_at.clone(),
    }
}

/// AGT-072 — the lines of a new operation previewed, without the ids made up to preview it:
/// their own, the operation's and its group's, none of which will ever be recorded.
pub(super) fn leave_out_ids(lines: &mut Value) {
    for line in lines.as_array_mut().into_iter().flatten() {
        for field in [
            "id",
            "transfer_id",
            "share_exchange_id",
            "operation_group_id",
        ] {
            if let Some(id) = line.get_mut(field) {
                *id = Value::Null;
            }
        }
    }
}

/// AGT-072 — a transfer previewed: its parts, with no id unless they keep theirs, and each
/// account on the evening of its date without it and with it.
pub(super) async fn previewed_on_both(
    tools: &AgentTools,
    previewed: NamedTransfer<TransferPreview>,
    keep_their_ids: bool,
) -> Result<Value, Refusal> {
    let NamedTransfer {
        outcome: previewed,
        sending,
        receiving,
        date,
        ..
    } = previewed;
    let shown: Vec<_> = previewed.parts.iter().map(TransactionView::from).collect();
    let mut parts = serde_json::to_value(&shown).map_err(|_| portfolio_unreadable())?;
    if !keep_their_ids {
        leave_out_ids(&mut parts);
    }
    let as_of = |account_id, transactions| async move {
        account_as_of(
            &tools.account_service,
            &*tools.asset_service,
            account_id,
            transactions,
            date,
        )
        .await
        .map_err(|error| refusal_from_account(&error))
    };
    as_json(&serde_json::json!({
        "status": "previewed",
        "transactions": parts,
        "date": date,
        "from": {
            "account": sending.account_name,
            "currency": sending.currency,
            "before": as_of(&sending.account_id, &previewed.sending_before).await?,
            "after": as_of(&sending.account_id, &previewed.sending_after).await?,
        },
        "to": {
            "account": receiving.account_name,
            "currency": receiving.currency,
            "before": as_of(&receiving.account_id, &previewed.receiving_before).await?,
            "after": as_of(&receiving.account_id, &previewed.receiving_after).await?,
        },
    }))
}

/// AGT-065A — a transfer read as `record_transfer` reads it.
fn transfer_of(arguments: &Value) -> Result<TransferByName, Refusal> {
    Ok(TransferByName {
        from: text(arguments, "from")?.to_string(),
        to: text(arguments, "to")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        quantity: required_quantity(arguments, "quantity")?,
        received: quantity(arguments, "received")?,
        rate: figure(arguments, "rate")?,
        note: note(arguments)?,
    })
}
