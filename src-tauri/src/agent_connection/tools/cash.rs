//! AGT-060 — the deposit and the withdrawal an agent records or previews (AGT-072): the
//! account by its name, the amount and the date, through the cash use case.

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::cash::{self, Cash, CashAmount};
use crate::use_cases::transaction::shared::{marked_by_agent, Previewed, Refusal as Worded};

use super::{amount, note, optional_date, text, today, AgentTools, Granted, Refusal};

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
        date: optional_date(arguments, "date")?,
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
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.cash));
        let accounts = Arc::clone(&self.account_service);
        let assets = Arc::clone(&self.asset_service);
        self.record_marked(granted, move |today, mark| async move {
            let recorded = cash::record_cash(&by_name, &uc, asked, way, today).await?;
            marked_by_agent(&*accounts, &*assets, recorded, &mark).await
        })
        .await
    }

    /// AGT-072 — the deposit or the withdrawal previewed, recording nothing.
    pub(super) async fn preview_cash(
        &self,
        inner: &Value,
        way: Cash,
    ) -> Result<Previewed, Refusal> {
        cash::preview_cash(&self.by_name, &self.cash, cash_of(inner)?, way, today())
            .await
            .map_err(|refusal| Refusal::from(Worded::from(refusal)))
    }
}
