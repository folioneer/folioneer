//! AGT-065B — a share exchange an agent records: a merger or an acquisition giving one asset
//! for another within an account, the cost moved (SHX), marked part by part.

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{AgentRecording, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::holding_transaction::{code_of, refusal_from_account, NamedTarget};
use crate::use_cases::share_exchange::{
    AgentShareExchangeError, ShareExchangeError, ShareExchangeRequest, ShareExchangeTask,
};

use super::{
    as_json, figure, note, optional_text, portfolio_unreadable, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

/// A share exchange as the agent sent it.
struct TypedShareExchange {
    account: String,
    given: String,
    received: String,
    date: Option<String>,
    quantity_given: i64,
    quantity_received: i64,
    cash: Option<i64>,
    cash_rate: Option<i64>,
    value: Option<i64>,
    value_rate: Option<i64>,
    note: Option<String>,
}

impl AgentTools {
    /// AGT-065B — records a share exchange through the window's (SHX-010 to SHX-029), each
    /// part marked with the agent and its session (AGT-045).
    pub(super) async fn record_share_exchange(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let typed = share_exchange_of(arguments)?;
        // AGT-047 — each part takes a place of the limit: the two sides and a cash part.
        let part_count = if typed.cash.is_some() { 3 } else { 2 };
        if !granted.may_record(part_count) {
            return Err(session_limit_reached());
        }
        let (given, received, request) = self.named_exchange(typed).await?;
        let mark = AgentRecording {
            agent: granted.client.clone(),
            session: granted.key.clone(),
            session_started_at: granted.started_at.clone(),
        };
        let exchange = Arc::clone(&self.share_exchange);
        let account_id = given.account_id.clone();
        // AGT-049 — once started, the exchange and its marks run to their end, whatever
        // becomes of the connection that asked.
        let outcome = crate::context::account::spawn_within_profile(async move {
            exchange
                .record_share_exchange_by_agent(&account_id, request, &mark)
                .await
                .map_err(|error| refusal_from_agent_share_exchange(&error))
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent share exchange: the task ended early");
            portfolio_unreadable()
        })?;
        let parts = outcome?;
        for _ in &parts {
            granted.count_marked_transaction();
        }
        self.tell_recordings(granted).await;
        tracing::info!(target: BACKEND, session = granted.session_id, parts = parts.len(), "agent recorded a share exchange");
        as_json(&serde_json::json!({
            "status": "recorded",
            "transactions": parts.iter().map(TransactionView::from).collect::<Vec<_>>(),
            "account": given.account_name,
            "currency": given.currency,
            "given": given.asset_reference,
            "received": received.asset_reference,
        }))
    }

    /// AGT-072 — what `record_share_exchange` would do, nothing written: the parts with no id
    /// and the account on the evening of the date without the exchange and with it.
    pub(super) async fn preview_share_exchange(&self, arguments: &Value) -> Result<Value, Refusal> {
        let typed = share_exchange_of(arguments)?;
        let (given, received, request) = self.named_exchange(typed).await?;
        let date = request.date.clone();
        let previewed = self
            .share_exchange
            .preview_share_exchange(&given.account_id, request)
            .await
            .map_err(|error| refusal_from_share_exchange(&error))?;
        let shown: Vec<_> = previewed.parts.iter().map(TransactionView::from).collect();
        let mut parts = serde_json::to_value(&shown).map_err(|_| portfolio_unreadable())?;
        if let Some(parts) = parts.as_array_mut() {
            for part in parts {
                for field in ["id", "share_exchange_id"] {
                    if let Some(value) = part.get_mut(field) {
                        *value = Value::Null;
                    }
                }
            }
        }
        as_json(&serde_json::json!({
            "status": "previewed",
            "transactions": parts,
            "account": given.account_name,
            "currency": given.currency,
            "given": given.asset_reference,
            "received": received.asset_reference,
            "date": date,
            "before": self.recorder.account_as_of(&given.account_id, &previewed.before, &date).await,
            "after": self.recorder.account_as_of(&given.account_id, &previewed.after, &date).await,
        }))
    }

    /// The account and the two assets found by name, and the request the exchange takes.
    async fn named_exchange(
        &self,
        typed: TypedShareExchange,
    ) -> Result<(NamedTarget, NamedTarget, ShareExchangeRequest), Refusal> {
        let (given, received) = self
            .recorder
            .find_share_exchange_by_name(&typed.account, &typed.given, &typed.received)
            .await
            .map_err(|refusal| Refusal {
                code: refusal.code,
                message: refusal.message,
            })?;
        let request = ShareExchangeRequest {
            asset_given_id: given.asset_id.clone(),
            asset_received_id: received.asset_id.clone(),
            date: typed.date.unwrap_or_else(today),
            quantity_given: typed.quantity_given,
            quantity_received: typed.quantity_received,
            cash_paid: typed.cash,
            cash_rate: typed.cash_rate,
            value_received: typed.value,
            value_rate: typed.value_rate,
            note: typed.note,
            spin_off: false,
            spin_off_percentage: None,
            fraction: None,
        };
        Ok((given, received, request))
    }
}

/// AGT-065B — a share exchange read as `record_share_exchange` reads it.
fn share_exchange_of(arguments: &Value) -> Result<TypedShareExchange, Refusal> {
    Ok(TypedShareExchange {
        account: text(arguments, "account")?.to_string(),
        given: text(arguments, "given")?.to_string(),
        received: text(arguments, "received")?.to_string(),
        date: optional_text(arguments, "date")?,
        quantity_given: required_quantity(arguments, "quantity_given")?,
        quantity_received: required_quantity(arguments, "quantity_received")?,
        cash: figure(arguments, "cash")?,
        cash_rate: figure(arguments, "cash_rate")?,
        value: figure(arguments, "value")?,
        value_rate: figure(arguments, "value_rate")?,
        note: note(arguments)?,
    })
}

/// AGT-049 — a share exchange refused, or not written with its marks.
fn refusal_from_agent_share_exchange(error: &AgentShareExchangeError) -> Refusal {
    match error {
        AgentShareExchangeError::Refused(error) => refusal_from_share_exchange(error),
        AgentShareExchangeError::NotRecorded => Refusal {
            code: "NotRecorded".to_string(),
            message:
                "the share exchange could not be recorded and marked as an agent's, so nothing was recorded: try again"
                    .to_string(),
        },
    }
}

/// AGT-065B — the share exchange's refusals keep their codes (CLI-021).
fn refusal_from_share_exchange(error: &ShareExchangeError) -> Refusal {
    match error {
        ShareExchangeError::Account(error) => {
            let refusal = refusal_from_account(error);
            Refusal {
                code: refusal.code,
                message: refusal.message,
            }
        }
        ShareExchangeError::UseCase(task) => Refusal {
            code: code_of(task),
            message: match task {
                ShareExchangeTask::AssetNotFound => "the asset no longer exists".to_string(),
                ShareExchangeTask::ArchivedAsset => {
                    "the asset is archived: unarchive it to exchange it".to_string()
                }
                ShareExchangeTask::ShareExchangeOfCash => {
                    "cash is not exchanged: give the cash paid as cash".to_string()
                }
            },
        },
    }
}
