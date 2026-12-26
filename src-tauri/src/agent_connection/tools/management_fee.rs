//! AGT-066 — a one-off management fee an agent records: the account and the asset by their
//! names, the date and one of the two figures; never previewed (AGT-072).

use std::sync::Arc;

use serde_json::Value;

use crate::use_cases::transaction::management_fee::{record_named_management_fee, ManagementFee};

use super::{figure, note, optional_date, quantity, text, AgentTools, Granted, Refusal};

/// AGT-066 — a management fee, read as its tool reads it.
fn fee_of(arguments: &Value) -> Result<ManagementFee, Refusal> {
    // AGT-066 — neither and both figures are refused by the window's rules (FEE-021).
    let (percent, resulting_quantity) = (
        figure(arguments, "percent")?,
        quantity(arguments, "resulting_quantity")?,
    );
    Ok(ManagementFee {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        percent,
        resulting_quantity,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-066 / AGT-044 — records the fee the agent named, marked as the agent's (AGT-049).
    pub(super) async fn record_management_fee(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = fee_of(arguments)?;
        let (by_name, fees) = (Arc::clone(&self.by_name), Arc::clone(&self.management_fee));
        self.record_marked(granted, move |today| async move {
            record_named_management_fee(&by_name, &fees, asked, today).await
        })
        .await
    }
}
