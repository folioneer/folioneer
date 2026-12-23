//! AGT-065B — a share exchange an agent records: a merger or an acquisition giving one asset
//! for another within an account, the cost moved (SHX), marked part by part.

use jiff::civil::Date;
use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{AgentRecording, FractionPart, FractionView, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::shared::name_lookup::NamedTarget;
use crate::use_cases::transaction::holding_transaction::decimal;
use crate::use_cases::transaction::share_exchange::{
    AgentShareExchangeError, ShareExchangeError, ShareExchangeRequest, ShareExchangeTask,
};
use crate::use_cases::transaction::shared::{account_as_of, code_of, refusal_from_account};

use super::{
    amount, as_json, figure, note, optional_date, portfolio_unreadable, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

/// A share exchange as the agent sent it.
struct TypedShareExchange {
    account: String,
    given: String,
    received: String,
    date: Option<Date>,
    quantity_given: i64,
    quantity_received: i64,
    cash: Option<i64>,
    cash_rate: Option<i64>,
    value: Option<i64>,
    value_rate: Option<i64>,
    note: Option<String>,
    /// SHX-010B — a spin-off: the original kept, no quantity given up.
    spin_off: bool,
    /// SHX-010B — a spin-off's percentage of the original's cost (millionths of a percent).
    spin_off_percentage: Option<i64>,
    /// FRA-024 — a fraction of the shares received sold for cash, recorded with it.
    fraction: Option<FractionPart>,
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
        // AGT-047 — each line takes a place of the limit: the two sides, a cash part and a
        // Fraction (FRA-024).
        let part_count = 2 + u32::from(typed.cash.is_some()) + u32::from(typed.fraction.is_some());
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
        let outcome = crate::agent_connection::under_way::spawn_until_recorded(async move {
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
        let date = request.date;
        let previewed = self
            .share_exchange
            .preview_share_exchange(&given.account_id, request)
            .await
            .map_err(|error| refusal_from_share_exchange(&error))?;
        let shown: Vec<_> = previewed.parts.iter().map(TransactionView::from).collect();
        let fraction = previewed.fraction.as_ref().map(fraction_shown);
        let mut parts = serde_json::to_value(&shown).map_err(|_| portfolio_unreadable())?;
        if let Some(parts) = parts.as_array_mut() {
            for part in parts {
                for field in ["id", "share_exchange_id", "operation_group_id"] {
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
            "fraction": fraction,
            "before": account_as_of(&*self.account_service, &*self.asset_service, &given.account_id, &previewed.before, date).await,
            "after": account_as_of(&*self.account_service, &*self.asset_service, &given.account_id, &previewed.after, date).await,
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
            spin_off: typed.spin_off,
            spin_off_percentage: typed.spin_off_percentage,
            fraction: typed.fraction,
        };
        Ok((given, received, request))
    }
}

/// AGT-065B — a share exchange read as `record_share_exchange` reads it.
fn share_exchange_of(arguments: &Value) -> Result<TypedShareExchange, Refusal> {
    let spin_off = match arguments.get("spin_off") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(spin_off)) => *spin_off,
        Some(_) => {
            return Err(Refusal {
                code: "InvalidArguments".to_string(),
                message: "spin_off is true or false".to_string(),
            })
        }
    };
    Ok(TypedShareExchange {
        spin_off,
        spin_off_percentage: figure(arguments, "spin_off_percentage")?,
        fraction: fraction_of(arguments)?,
        account: text(arguments, "account")?.to_string(),
        given: text(arguments, "given")?.to_string(),
        received: text(arguments, "received")?.to_string(),
        date: optional_date(arguments, "date")?,
        // SHX-010B — a spin-off gives up nothing: none sent reads as 0.
        quantity_given: if spin_off
            && matches!(arguments.get("quantity_given"), None | Some(Value::Null))
        {
            0
        } else {
            required_quantity(arguments, "quantity_given")?
        },
        quantity_received: required_quantity(arguments, "quantity_received")?,
        cash: figure(arguments, "cash")?,
        cash_rate: figure(arguments, "cash_rate")?,
        value: figure(arguments, "value")?,
        value_rate: figure(arguments, "value_rate")?,
        note: note(arguments)?,
    })
}

/// FRA-024 — the fraction sold for cash with the exchange: its quantity, the cash credited and
/// the day it was paid, read as a recording's (AGT-048).
pub(super) fn fraction_of(arguments: &Value) -> Result<Option<FractionPart>, Refusal> {
    match arguments.get("fraction") {
        None | Some(Value::Null) => Ok(None),
        Some(fraction @ Value::Object(_)) => Ok(Some(FractionPart {
            quantity: required_quantity(fraction, "quantity")
                .map_err(|refusal| within_fraction(refusal, "quantity"))?,
            cash: amount(fraction, "cash").map_err(|refusal| within_fraction(refusal, "cash"))?,
            date: optional_date(fraction, "date")
                .map_err(|refusal| within_fraction(refusal, "date"))?,
        })),
        Some(_) => Err(Refusal {
            code: "InvalidArguments".to_string(),
            message: "fraction is an object: quantity, cash and an optional date".to_string(),
        }),
    }
}

/// A refusal of a field of `fraction`, named as `fraction.{field}`.
fn within_fraction(refusal: Refusal, field: &str) -> Refusal {
    Refusal {
        code: refusal.code,
        message: refusal
            .message
            .replacen(field, &format!("fraction.{field}"), 1),
    }
}

/// FRA-025 — the Fraction a preview would record, its figures as decimals.
pub(super) fn fraction_shown(fraction: &FractionView) -> Value {
    serde_json::json!({
        "quantity": fraction.quantity,
        "date": fraction.date,
        "cash": decimal(fraction.cash),
        "cost": decimal(fraction.cost),
        "realized_pnl": decimal(fraction.realized_pnl),
        "held_after": fraction.held_after,
        "brought_in": fraction.brought_in,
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
