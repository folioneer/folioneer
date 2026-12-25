//! AGT-065A — a transfer an agent records: a holding moved from one account to another at
//! its cost (TRF), through the window's transfer and marked part by part.

use jiff::civil::Date;
use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{AgentRecording, TransactionView, TransferPreview};
use crate::core::BACKEND;
use crate::use_cases::shared::name_lookup::NamedTarget;
use crate::use_cases::transaction::shared::{account_as_of, code_of, refusal_from_account};
use crate::use_cases::transaction::transfer::{
    find_transfer_by_name, AgentTransferError, TransferError, TransferFigures, TransferTask,
};

use super::{
    as_json, figure, note, optional_date, portfolio_unreadable, quantity, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

/// A transfer as the agent sent it.
struct TypedTransfer {
    from: String,
    to: String,
    asset: String,
    date: Option<Date>,
    quantity: i64,
    received: Option<i64>,
    rate: Option<i64>,
    note: Option<String>,
}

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
        let (sending, receiving, figures) = self.named(typed).await?;
        let mark = marked_by(granted);
        let transfer = Arc::clone(&self.transfer);
        let (from_id, to_id, asset_id) = (
            sending.account_id.clone(),
            receiving.account_id.clone(),
            sending.asset_id.clone(),
        );
        // AGT-049 — once started, the transfer and its marks run to their end, whatever
        // becomes of the connection that asked.
        let outcome = crate::agent_connection::under_way::spawn_until_recorded(async move {
            let parts = transfer
                .record_transfer_by_agent(&from_id, &to_id, asset_id, figures, &mark)
                .await
                .map_err(|error| refusal_from_agent_transfer(&error))?;
            Ok::<_, Refusal>(parts)
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent transfer: the task ended early");
            portfolio_unreadable()
        })?;
        let parts = outcome?;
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
            "asset": sending.asset_reference,
        }))
    }

    /// AGT-072 — what `record_transfer` would do, nothing written: the parts with no id and
    /// each account on the evening of the date without the transfer and with it.
    pub(super) async fn preview_transfer(&self, arguments: &Value) -> Result<Value, Refusal> {
        let typed = transfer_of(arguments)?;
        let (sending, receiving, figures) = self.named(typed).await?;
        let date = figures.date;
        let previewed = self
            .transfer
            .preview_transfer(
                &sending.account_id,
                &receiving.account_id,
                sending.asset_id.clone(),
                figures,
            )
            .await
            .map_err(|error| refusal_from_transfer(&error))?;
        let asset = sending.asset_reference.clone();
        let (sending, receiving) = (sending.into(), receiving.into());
        let mut answer =
            previewed_on_both(self, previewed, &sending, &receiving, date, false).await?;
        if let Some(answer) = answer.as_object_mut() {
            answer.insert("asset".to_string(), Value::String(asset));
        }
        Ok(answer)
    }

    /// The two accounts and the asset found by name, and the figures the transfer takes:
    /// the quantity received the quantity sent when none is given (TRF-021).
    async fn named(
        &self,
        typed: TypedTransfer,
    ) -> Result<(NamedTarget, NamedTarget, TransferFigures), Refusal> {
        let (sending, receiving) = find_transfer_by_name(
            &self.account_service,
            &*self.asset_service,
            &typed.from,
            &typed.to,
            &typed.asset,
        )
        .await?;
        let figures = TransferFigures {
            date: typed.date.unwrap_or_else(today),
            quantity_sent: typed.quantity,
            quantity_received: typed.received.unwrap_or(typed.quantity),
            exchange_rate: typed.rate,
            note: typed.note,
        };
        Ok((sending, receiving, figures))
    }
}

/// An account of a transfer, as a preview names it.
pub(super) struct Side {
    pub(super) account_id: String,
    pub(super) account_name: String,
    pub(super) currency: String,
}

impl From<NamedTarget> for Side {
    fn from(target: NamedTarget) -> Self {
        Self {
            account_id: target.account_id,
            account_name: target.account_name,
            currency: target.currency,
        }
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
/// account on the evening of `date` without it and with it.
pub(super) async fn previewed_on_both(
    tools: &AgentTools,
    previewed: TransferPreview,
    sending: &Side,
    receiving: &Side,
    date: Date,
    keep_their_ids: bool,
) -> Result<Value, Refusal> {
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
fn transfer_of(arguments: &Value) -> Result<TypedTransfer, Refusal> {
    Ok(TypedTransfer {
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

/// AGT-049 — a transfer refused, or not written with its marks.
pub(super) fn refusal_from_agent_transfer(error: &AgentTransferError) -> Refusal {
    match error {
        AgentTransferError::Refused(error) => refusal_from_transfer(error),
        AgentTransferError::NotRecorded => Refusal {
            code: "NotRecorded".to_string(),
            message:
                "the transfer could not be recorded and marked as an agent's, so nothing was recorded: try again"
                    .to_string(),
        },
    }
}

/// AGT-065A / AGT-090 — the transfer's refusals keep their codes (CLI-021).
pub(in crate::agent_connection) fn refusal_from_transfer(error: &TransferError) -> Refusal {
    match error {
        TransferError::Account(error) => {
            let refusal = refusal_from_account(error);
            Refusal {
                code: refusal.code,
                message: refusal.message,
            }
        }
        TransferError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                TransferTask::AssetNotFound => "the asset no longer exists".to_string(),
                TransferTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to transfer it".to_string()
                }
                TransferTask::TransferOfCash => {
                    "cash is moved with record_cash_transfer".to_string()
                }
            },
        },
    }
}
