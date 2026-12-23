//! AGT-060 — the Account Fee an agent records or previews (AGT-072): the account by its name,
//! the amount and the date, through the account fee use case.

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::account_fee::{self, FeeAmount};
use crate::use_cases::transaction::shared::{marked_by_agent, Previewed, Refusal as Worded};

use super::{amount, note, optional_date, text, today, AgentTools, Granted, Refusal};

/// AGT-060 — an Account Fee: the account, the amount, the date and the note.
fn fee_of(arguments: &Value) -> Result<FeeAmount, Refusal> {
    Ok(FeeAmount {
        account: text(arguments, "account")?.to_string(),
        date: optional_date(arguments, "date")?,
        amount: amount(arguments, "amount")?,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-060 / AGT-044 — records the Account Fee the agent named, marked as the agent's
    /// (AGT-049).
    pub(super) async fn record_account_fee(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = fee_of(arguments)?;
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.account_fee));
        let accounts = Arc::clone(&self.account_service);
        let assets = Arc::clone(&self.asset_service);
        self.record_marked(granted, move |today, mark| async move {
            let recorded = account_fee::record_named_fee(&by_name, &uc, asked, today).await?;
            marked_by_agent(&*accounts, &*assets, recorded, &mark).await
        })
        .await
    }

    /// AGT-072 — the Account Fee previewed, recording nothing.
    pub(super) async fn preview_account_fee(&self, inner: &Value) -> Result<Previewed, Refusal> {
        account_fee::preview_named_fee(&self.by_name, &self.account_fee, fee_of(inner)?, today())
            .await
            .map_err(|refusal| Refusal::from(Worded::from(refusal)))
    }
}
