//! AGT-065I — the return of capital an agent records and previews (AGT-072): the account and
//! the asset by their names, through the return of capital's use case.

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::return_of_capital::{self, ReturnOfCapitalPaid};
use crate::use_cases::transaction::shared::Previewed;

use super::{amount, figure, note, optional_date, text, today, AgentTools, Granted, Refusal};

/// A return of capital: the account, the asset that paid it back, the total received, its
/// rate and the date, read as a dividend's are.
fn paid_of(arguments: &Value) -> Result<ReturnOfCapitalPaid, Refusal> {
    Ok(ReturnOfCapitalPaid {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        amount: amount(arguments, "amount")?,
        rate: figure(arguments, "rate")?,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-065I — records the return of capital the agent named, marked as the agent's
    /// (AGT-049).
    pub(super) async fn record_return_of_capital(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = paid_of(arguments)?;
        let (by_name, uc) = (
            Arc::clone(&self.by_name),
            Arc::clone(&self.return_of_capital),
        );
        self.record_marked(granted, move |today| async move {
            return_of_capital::record_named_return_of_capital(&by_name, &uc, asked, today).await
        })
        .await
    }

    /// AGT-072 — the return of capital previewed, recording nothing.
    pub(super) async fn preview_return_of_capital(
        &self,
        inner: &Value,
    ) -> Result<Previewed, Refusal> {
        return_of_capital::preview_named_return_of_capital(
            &self.by_name,
            &self.return_of_capital,
            paid_of(inner)?,
            today(),
        )
        .await
        .map_err(Refusal::from)
    }
}
