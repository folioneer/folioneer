//! AGT-065B — a share exchange an agent records: a merger or an acquisition giving one asset
//! for another within an account, the cost moved (SHX), marked part by part.

use crate::context::account::EntryDate;
use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{FractionPart, FractionView, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::transaction::share_exchange::{
    preview_named_share_exchange, record_named_share_exchange, NamedShareExchange,
    ShareExchangeByName,
};
use crate::use_cases::transaction::shared::{account_as_of, decimal, refusal_from_account};

use super::transfer::{leave_out_ids, marked_by};
use super::{
    amount, as_json, figure, note, optional_date, portfolio_unreadable, required_quantity,
    session_limit_reached, text, today, AgentTools, Granted, Refusal,
};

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
        let mark = marked_by(granted);
        let (by_name, exchange) = (Arc::clone(&self.by_name), Arc::clone(&self.share_exchange));
        // AGT-049 — once started, the exchange and its marks run to their end, whatever
        // becomes of the connection that asked.
        let NamedShareExchange {
            outcome: parts,
            given,
            received,
            ..
        } = crate::agent_connection::under_way::spawn_until_recorded(async move {
            record_named_share_exchange(&by_name, &exchange, typed, today(), &mark).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent share exchange: the task ended early");
            portfolio_unreadable()
        })??;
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
        let NamedShareExchange {
            outcome: previewed,
            given,
            received,
            date,
        } = preview_named_share_exchange(&self.by_name, &self.share_exchange, typed, today())
            .await?;
        let shown: Vec<_> = previewed.parts.iter().map(TransactionView::from).collect();
        let fraction = previewed.fraction.as_ref().map(fraction_shown);
        let mut parts = serde_json::to_value(&shown).map_err(|_| portfolio_unreadable())?;
        leave_out_ids(&mut parts);
        let account_id = &given.account_id;
        let as_of = |transactions| async move {
            account_as_of(
                &self.account_service,
                &*self.asset_service,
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
            "account": given.account_name,
            "currency": given.currency,
            "given": given.asset_reference,
            "received": received.asset_reference,
            "date": date,
            "fraction": fraction,
            "before": as_of(&previewed.before).await?,
            "after": as_of(&previewed.after).await?,
        }))
    }
}

/// AGT-065B — a share exchange read as `record_share_exchange` reads it.
fn share_exchange_of(arguments: &Value) -> Result<ShareExchangeByName, Refusal> {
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
    Ok(ShareExchangeByName {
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
                .map_err(|refusal| within_fraction(refusal, "date"))?
                .map(|paid_on| EntryDate::new(paid_on, today())),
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
