//! AGT-060 — the deposit and the withdrawal an agent records or previews (AGT-072): the
//! account by its name, the amount and the date, through the cash use case.

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::cash::{Cash, CashAmount};
use crate::use_cases::transaction::shared::Previewed;

use super::{amount, note, optional_text, text, today, AgentTools, Granted, Refusal};

/// The way a cash tool moves cash; `None` for any other tool.
pub(super) fn way_of(tool: &str) -> Option<Cash> {
    match tool {
        "record_deposit" => Some(Cash::PaidIn),
        "record_withdrawal" => Some(Cash::TakenOut),
        _ => None,
    }
}

/// AGT-060 — a deposit or a withdrawal: the account, the amount and the date.
fn cash_of(arguments: &Value) -> Result<CashAmount, Refusal> {
    Ok(CashAmount {
        account: text(arguments, "account")?.to_string(),
        date: optional_text(arguments, "date")?,
        amount: amount(arguments, "amount")?,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-060 / AGT-044 — records the deposit or the withdrawal the agent named, marked as the
    /// agent's (AGT-049).
    pub(super) async fn record_cash(
        &self,
        granted: &Granted,
        way: Cash,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = cash_of(arguments)?;
        let cash = Arc::clone(&self.cash);
        self.record_marked(granted, move |today, mark| async move {
            let recorded = cash.record_named(asked, way, &today).await?;
            cash.mark_by_agent(recorded, &mark).await
        })
        .await
    }

    /// AGT-072 — the deposit or the withdrawal previewed, recording nothing.
    pub(super) async fn preview_cash(
        &self,
        inner: &Value,
        way: Cash,
    ) -> Result<Previewed, Refusal> {
        self.cash
            .preview_named(cash_of(inner)?, way, &today())
            .await
            .map_err(Refusal::from)
    }
}
