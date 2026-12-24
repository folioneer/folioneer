//! AGT-063 / AGT-063A — the split and the free shares an agent records, and previews (AGT-072),
//! alone or with the fraction sold for cash: the account and the asset by their names, through
//! the split use case.

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::{FractionPart, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::transaction::shared::Previewed;
use crate::use_cases::transaction::split::{self, FreeShares, SplitAsked, StockSplit};

use super::fraction::{ended_early, mark_of, refused};
use super::share_exchange::{fraction_of, fraction_shown};
use super::{
    as_json, note, optional_date, required_quantity, session_limit_reached, text, today,
    unreachable_recording, AgentTools, Granted, Refusal,
};

/// What `tool` asks recorded of `arguments`; `None` for a tool that records neither.
pub(super) fn asked(tool: &str, arguments: &Value) -> Option<Result<SplitAsked, Refusal>> {
    match tool {
        "record_split" => Some(stock_split(arguments).map(SplitAsked::Split)),
        "record_free_shares" => Some(free_shares(arguments).map(SplitAsked::FreeShares)),
        _ => None,
    }
}

/// AGT-063A — what `tool` asks with the fraction it was given; `None` without one, and for a
/// tool that records neither.
pub(super) fn asked_with_fraction(
    tool: &str,
    arguments: &Value,
) -> Result<Option<(SplitAsked, FractionPart)>, Refusal> {
    let Some(asked) = asked(tool, arguments) else {
        return Ok(None);
    };
    let Some(fraction) = fraction_of(arguments)? else {
        return Ok(None);
    };
    Ok(Some((asked?, fraction)))
}

fn stock_split(arguments: &Value) -> Result<StockSplit, Refusal> {
    Ok(StockSplit {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        new: whole(arguments, "new")?,
        old: whole(arguments, "old")?,
        note: note(arguments)?,
    })
}

fn free_shares(arguments: &Value) -> Result<FreeShares, Refusal> {
    Ok(FreeShares {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        quantity: required_quantity(arguments, "quantity")?,
        note: note(arguments)?,
    })
}

/// AGT-063 — a part of a split's ratio: a whole number, as text or as a JSON number. The
/// refusal repeats at most the first 40 characters of what was sent.
pub(super) fn whole(arguments: &Value, name: &str) -> Result<i64, Refusal> {
    let not_whole = |sent: &str| Refusal {
        code: "InvalidFigure".to_string(),
        message: format!("{name} is not a whole number{sent}"),
    };
    let typed = match arguments.get(name) {
        None | Some(Value::Null) => {
            return Err(Refusal {
                code: "MissingArgument".to_string(),
                message: format!("{name} is missing"),
            })
        }
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(_) => return Err(not_whole("")),
    };
    typed.trim().parse().map_err(|_| {
        let shown: String = typed.chars().take(40).collect();
        not_whole(&format!(": \"{}\"", shown.escape_debug()))
    })
}

impl AgentTools {
    /// AGT-063 / AGT-063A — records what the agent named, marked as the agent's (AGT-049).
    pub(super) async fn record_split(
        &self,
        granted: &Granted,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = asked(tool, arguments).unwrap_or_else(|| unreachable_recording(tool))?;
        if let Some(fraction) = fraction_of(arguments)? {
            return self
                .record_split_with_fraction(granted, asked, fraction)
                .await;
        }
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.split));
        self.record_marked(granted, move |today| async move {
            split::record_named_split(&by_name, &uc, asked, today).await
        })
        .await
    }

    /// AGT-072 — what the agent named previewed, recording nothing.
    pub(super) async fn preview_split(&self, asked: SplitAsked) -> Result<Previewed, Refusal> {
        split::preview_named_split(&self.by_name, &self.split, asked, today())
            .await
            .map_err(Refusal::from)
    }

    /// AGT-063A — free shares or a split, `asked`, recorded with `fraction`: both lines
    /// in one write, each marked and counted (AGT-045, AGT-047, AGT-049).
    async fn record_split_with_fraction(
        &self,
        granted: &Granted,
        asked: SplitAsked,
        fraction: FractionPart,
    ) -> Result<Value, Refusal> {
        if !granted.may_record(2) {
            return Err(session_limit_reached());
        }
        let mark = mark_of(granted);
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.split));
        let today = today();
        // AGT-049 — once started, the lines and their marks run to their end.
        let recorded = crate::agent_connection::under_way::spawn_until_recorded(async move {
            split::record_named_split_with_fraction(&by_name, &uc, asked, fraction, today, &mark)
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

    /// AGT-072 — what `record_split_with_fraction` would record, nothing written: the Fraction.
    pub(super) async fn preview_split_with_fraction(
        &self,
        asked: SplitAsked,
        fraction: FractionPart,
    ) -> Result<Value, Refusal> {
        let (view, found) = split::preview_named_split_with_fraction(
            &self.by_name,
            &self.split,
            asked,
            fraction,
            today(),
        )
        .await
        .map_err(refused)?;
        as_json(&serde_json::json!({
            "status": "previewed",
            "fraction": fraction_shown(&view),
            "account": found.account.name,
            "currency": found.account.currency,
            "asset": found.asset_reference,
        }))
    }
}
