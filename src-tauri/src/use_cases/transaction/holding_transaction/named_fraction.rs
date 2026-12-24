//! A Fraction recorded on its own by what an AI agent named (AGT-065D): the account and the
//! asset found by name, its line marked as the agent's in the same write, and its preview.

use crate::context::account::{AccountError, AgentRecording, FractionEntry, FractionView};
use jiff::civil::Date;

use super::orchestrator::HoldingTransactionUseCase;
use crate::use_cases::shared::name_lookup::NamedTarget;
use crate::use_cases::transaction::shared::{
    not_recorded, refusal_from_account, refusal_from_lookup, Recorded, Refusal,
};

/// AGT-065D — a Fraction recorded on its own, as an AI agent names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionByName {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The day it was paid, or `None` for today.
    pub date: Option<Date>,
    /// The fraction sold (quantity units).
    pub quantity: i64,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The operation group it joins, if any (FRA-013).
    pub operation_group_id: Option<String>,
    /// The operation it names instead of a group, if any: the id of its line (FRA-013A).
    pub operation_id: Option<String>,
    /// Optional note.
    pub note: Option<String>,
}

impl HoldingTransactionUseCase {
    /// AGT-065D — a Fraction on its own recorded as an AI agent's, its account and asset found
    /// by name, its mark written with it.
    pub async fn record_fraction_named_by_agent(
        &self,
        typed: FractionByName,
        today: Date,
        mark: &AgentRecording,
    ) -> Result<Recorded, Refusal> {
        let (found, entry) = self.fraction_entry(typed, today).await?;
        let transaction = self
            .record_fraction_by_agent(&found.account_id, entry, mark)
            .await
            .map_err(|error| match error {
                AccountError::DatabaseError => not_recorded(),
                error => refusal_from_account(&error),
            })?;
        Ok(Recorded {
            transaction: Box::new(transaction),
            account_name: found.account_name,
            currency: found.currency,
            asset_reference: Some(found.asset_reference),
            zero_cost: false,
        })
    }

    /// AGT-072 — the Fraction `record_fraction_named_by_agent` would record, nothing written.
    pub async fn preview_fraction_named(
        &self,
        typed: FractionByName,
        today: Date,
    ) -> Result<(FractionView, NamedTarget), Refusal> {
        let (found, entry) = self.fraction_entry(typed, today).await?;
        let view = self
            .preview_fraction(&found.account_id, entry)
            .await
            .map_err(|error| refusal_from_account(&error))?;
        Ok((view, found))
    }

    /// The account and the asset `typed` names, and the Fraction it describes.
    async fn fraction_entry(
        &self,
        typed: FractionByName,
        today: Date,
    ) -> Result<(NamedTarget, FractionEntry), Refusal> {
        let found = self
            .find_by_name(&typed.account, &typed.asset)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let entry = FractionEntry {
            asset_id: found.asset_id.clone(),
            date: typed.date.unwrap_or(today),
            quantity: typed.quantity,
            cash: typed.cash,
            operation_group_id: typed.operation_group_id,
            operation_id: typed.operation_id,
            note: typed.note,
        };
        Ok((found, entry))
    }
}
