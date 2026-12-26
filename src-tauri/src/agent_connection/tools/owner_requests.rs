//! What an agent asks the owner about a transaction the owner typed: its removal (AGT-080) and
//! its change (AGT-087), with what the owner is shown of it (AGT-081).

use serde_json::Value;

use super::dates::optional_date;
use super::figures::{figure, quantity_as_written};
use super::split::whole;
use super::{as_json, note, text, AgentTools, Refusal};
use crate::agent_connection::requests::{ChangeAnswer, RemovalAnswer, TransactionShown};
use crate::agent_connection::sessions::Granted;
use crate::context::account::{Transaction, TransactionView};
use crate::core::BACKEND;
use crate::use_cases::transaction::correction::{
    change_to_ask, removable_transaction, Change, Correction, TypedTransaction,
};

impl AgentTools {
    /// AGT-080 — the session asks the owner to remove a transaction the owner typed, and
    /// waits for the answer.
    pub(super) async fn request_removal(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let transaction_id = text(arguments, "transaction")?;
        let typed = removable_transaction(&self.correction, transaction_id)
            .await
            .map_err(Refusal::from)?;
        let shown = shown(&typed, &typed.transaction);
        tracing::info!(target: BACKEND, session = granted.session_id, transaction = %typed.transaction.id, "agent asks to remove a transaction the owner typed");
        match self.connections.ask_removal(granted, shown).await {
            RemovalAnswer::Removed => as_json(
                &serde_json::json!({ "status": "removed", "transaction": typed.transaction.id }),
            ),
            RemovalAnswer::Refused => Err(Refusal {
                code: "RemovalRefused".to_string(),
                message: "the owner did not remove this transaction".to_string(),
            }),
            RemovalAnswer::NotRemoved { code, message } => Err(Refusal { code, message }),
        }
    }

    /// AGT-087 — the session asks the owner to change a transaction the owner typed, and
    /// waits for the answer. What the window's correction would refuse is refused first.
    pub(super) async fn request_change(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let transaction_id = text(arguments, "transaction")?;
        let change = change_of(arguments)?;
        let asked = change_to_ask(&self.correction, transaction_id, change)
            .await
            .map_err(|refusal| {
                tracing::info!(target: BACKEND, session = granted.session_id, code = %refusal.code, "agent's change refused before asking the owner");
                Refusal {
                    code: refusal.code,
                    message: refusal.message,
                }
            })?;
        let id = asked.typed.transaction.id.clone();
        let as_it_is = shown(&asked.typed, &asked.typed.transaction);
        let becomes = shown(&asked.typed, &asked.becomes);
        tracing::info!(target: BACKEND, session = granted.session_id, transaction = %id, "agent asks to change a transaction the owner typed");
        match self
            .connections
            .ask_change(granted, as_it_is, becomes, asked.fields)
            .await
        {
            ChangeAnswer::Changed(changed) => as_json(
                &serde_json::json!({ "status": "changed", "transaction": TransactionView::from(&*changed) }),
            ),
            ChangeAnswer::Refused => Err(Refusal {
                code: "ChangeRefused".to_string(),
                message: "the owner did not change this transaction".to_string(),
            }),
            ChangeAnswer::NotChanged { code, message } => Err(Refusal { code, message }),
        }
    }
}

/// AGT-050 / AGT-087 — what a correction or a change request gives, as the window's
/// correction of each type takes it; what a type does not take is refused by the correction
/// use case.
pub(super) fn change_of(arguments: &Value) -> Result<Change, Refusal> {
    Ok(Change {
        correction: Correction {
            date: optional_date(arguments, "date")?,
            quantity: quantity_as_written(arguments, "quantity")?,
            price: figure(arguments, "price")?,
            total: figure(arguments, "total")?,
            fees: figure(arguments, "fees")?,
            rate: figure(arguments, "rate")?,
            note: note(arguments)?,
        },
        amount: figure(arguments, "amount")?,
        new: optional_whole(arguments, "new")?,
        old: optional_whole(arguments, "old")?,
    })
}

/// AGT-087 — a part of a split's ratio when it is given.
fn optional_whole(arguments: &Value, name: &str) -> Result<Option<i64>, Refusal> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => whole(arguments, name).map(Some),
    }
}

/// AGT-081 — `transaction`, a state of the transaction the owner typed, with the names `typed`
/// gives it.
pub(super) fn shown(typed: &TypedTransaction, transaction: &Transaction) -> TransactionShown {
    let (asset_name, asset_reference) = typed.asset.as_ref().map_or((None, None), |asset| {
        (Some(asset.name.clone()), Some(asset.reference.clone()))
    });
    let asset_currency = typed.asset.as_ref().map(|asset| asset.currency.as_str());
    let received_currency =
        transaction.amount_received_in(&typed.currency, asset_currency.unwrap_or(&typed.currency));
    TransactionShown {
        id: transaction.id.clone(),
        date: transaction.date,
        account: typed.account_name.clone(),
        currency: typed.currency.clone(),
        kind: transaction.transaction_type,
        asset_name,
        asset_reference,
        quantity: transaction.shown_quantity(),
        received_currency,
        amount: transaction.total_amount,
        unit_price: transaction.unit_price,
        fees: transaction.fees,
        exchange_rate: transaction.exchange_rate,
        note: transaction.note.clone(),
    }
}

#[cfg(test)]
#[path = "owner_requests_tests.rs"]
mod tests;
