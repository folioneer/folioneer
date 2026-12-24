//! AGT-044 — the opening balance, the purchase and the sale an agent records, and previews
//! (AGT-072): the account and the asset by their names, through the trade use case.

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::shared::Previewed;
use crate::use_cases::transaction::trade::{self, Target, Trade, TradeAmount, TradeAsked};

use super::{
    amount, figure, note, optional_date, required_quantity, text, today, unreachable_recording,
    AgentTools, Granted, Refusal,
};

/// What `tool` asks recorded of `arguments`; `None` for a tool that records none of the three.
pub(super) fn asked(tool: &str, arguments: &Value) -> Option<Result<TradeAsked, Refusal>> {
    match tool {
        "record_opening_balance" => Some(opening(arguments)),
        "record_purchase" => Some(trade(arguments).map(TradeAsked::Buy)),
        "record_sale" => Some(trade(arguments).map(TradeAsked::Sell)),
        _ => None,
    }
}

fn opening(arguments: &Value) -> Result<TradeAsked, Refusal> {
    Ok(TradeAsked::Open {
        target: target(arguments)?,
        total_cost: amount(arguments, "total_cost")?,
        rate: figure(arguments, "rate")?,
    })
}

/// The account, the asset, the quantity and the date of a recording.
pub(in crate::agent_connection) fn target(arguments: &Value) -> Result<Target, Refusal> {
    Ok(Target {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        quantity: required_quantity(arguments, "quantity")?,
    })
}

/// A purchase or a sale: a unit price or an all-in total, never both (CLI-013).
pub(in crate::agent_connection) fn trade(arguments: &Value) -> Result<Trade, Refusal> {
    let amount = match (figure(arguments, "price")?, figure(arguments, "total")?) {
        (Some(price), None) => TradeAmount::Price(price),
        (None, Some(total)) => TradeAmount::Total(total),
        _ => {
            return Err(Refusal {
                code: "InvalidArguments".to_string(),
                message: "give either price or total, not both".to_string(),
            })
        }
    };
    Ok(Trade {
        target: target(arguments)?,
        amount,
        fees: figure(arguments, "fees")?.unwrap_or(0),
        rate: figure(arguments, "rate")?.unwrap_or(1_000_000),
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-044 — records what the agent named, marked as the agent's (AGT-049).
    pub(super) async fn record_trade(
        &self,
        granted: &Granted,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = asked(tool, arguments).unwrap_or_else(|| unreachable_recording(tool))?;
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.trade));
        self.record_marked(granted, move |today| async move {
            trade::record_named_trade(&by_name, &uc, asked, today).await
        })
        .await
    }

    /// AGT-072 — what the agent named previewed, recording nothing.
    pub(super) async fn preview_trade(&self, asked: TradeAsked) -> Result<Previewed, Refusal> {
        trade::preview_named_trade(&self.by_name, &self.trade, asked, today())
            .await
            .map_err(Refusal::from)
    }
}
