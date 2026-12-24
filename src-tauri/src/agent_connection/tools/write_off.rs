//! AGT-065 — the write-off an agent records or previews (AGT-072): the account and the asset by
//! their names, the quantity and the reason, through the write-off use case.

use std::sync::Arc;

use serde_json::Value;

use crate::context::account::WriteOffReason;
use crate::use_cases::transaction::shared::Previewed;
use crate::use_cases::transaction::write_off::{self, WriteOff};

use super::{note, optional_date, required_quantity, text, today, AgentTools, Granted, Refusal};

/// AGT-065 — a write-off's reason: one of the four, by its name.
pub(super) fn write_off_reason(arguments: &Value) -> Result<WriteOffReason, Refusal> {
    text(arguments, "reason")?
        .trim()
        .parse()
        .map_err(|_| Refusal {
            code: "InvalidArguments".to_string(),
            message: "reason is one of NetworkFee, Dust, Lost, Other".to_string(),
        })
}

/// A write-off: the account, the asset, the quantity, the reason and the date.
fn write_off_of(arguments: &Value) -> Result<WriteOff, Refusal> {
    Ok(WriteOff {
        account: text(arguments, "account")?.to_string(),
        asset: text(arguments, "asset")?.to_string(),
        date: optional_date(arguments, "date")?,
        quantity: required_quantity(arguments, "quantity")?,
        reason: write_off_reason(arguments)?,
        note: note(arguments)?,
    })
}

impl AgentTools {
    /// AGT-065 / AGT-044 — records the write-off the agent named, marked as the agent's
    /// (AGT-049).
    pub(super) async fn record_write_off(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let asked = write_off_of(arguments)?;
        let (by_name, uc) = (Arc::clone(&self.by_name), Arc::clone(&self.write_off));
        self.record_marked(granted, move |today| async move {
            write_off::record_named_write_off(&by_name, &uc, asked, today).await
        })
        .await
    }

    /// AGT-072 — the write-off previewed, recording nothing.
    pub(super) async fn preview_write_off(&self, inner: &Value) -> Result<Previewed, Refusal> {
        write_off::preview_named_write_off(
            &self.by_name,
            &self.write_off,
            write_off_of(inner)?,
            today(),
        )
        .await
        .map_err(Refusal::from)
    }
}
