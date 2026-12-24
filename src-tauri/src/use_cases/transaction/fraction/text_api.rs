//! The Fraction recorded alone for a text surface, the AI agent (AGT-065D, AGT-072): what
//! `api.rs` is to the window, with the account and the asset by their names.

use jiff::civil::Date;

use super::orchestrator::FractionUseCase;
use crate::context::account::{AccountError, AgentRecording, FractionEntry, FractionView};
use crate::use_cases::shared::by_name::{ByName, HoldingAsked};
use crate::use_cases::transaction::shared::{
    not_recorded, refusal_from_account, Recorded, Refusal,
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

/// AGT-065D — a Fraction on its own recorded as an AI agent's, its account and asset found
/// by name, its mark written with it.
pub async fn record_named_fraction(
    by_name: &ByName,
    uc: &FractionUseCase,
    typed: FractionByName,
    today: Date,
    mark: &AgentRecording,
) -> Result<Recorded, Refusal> {
    let (found, entry) = found_with_entry(by_name, typed, today).await?;
    let account = found.account;
    let transaction = uc
        .record_fraction_by_agent(&account.id, entry, mark)
        .await
        .map_err(|error| match error {
            AccountError::DatabaseError => not_recorded(),
            error => refusal_from_account(&error),
        })?;
    Ok(Recorded {
        transaction: Box::new(transaction),
        account_name: account.name,
        currency: account.currency,
        asset_reference: Some(found.asset_reference),
        zero_cost: false,
    })
}

/// AGT-072 — the Fraction `record_named_fraction` would record, nothing written; with the
/// account and the asset as found.
pub async fn preview_named_fraction(
    by_name: &ByName,
    uc: &FractionUseCase,
    typed: FractionByName,
    today: Date,
) -> Result<(FractionView, HoldingAsked), Refusal> {
    let (found, entry) = found_with_entry(by_name, typed, today).await?;
    let view = uc
        .preview_fraction(&found.account.id, entry)
        .await
        .map_err(|error| refusal_from_account(&error))?;
    Ok((view, found))
}

/// The account and the asset `typed` names, and the Fraction it describes.
async fn found_with_entry(
    by_name: &ByName,
    typed: FractionByName,
    today: Date,
) -> Result<(HoldingAsked, FractionEntry), Refusal> {
    let found = by_name
        .holding(&typed.account, &typed.asset, typed.date, today)
        .await?;
    let entry = FractionEntry {
        asset_id: found.asset_id.clone(),
        date: found.account.date,
        quantity: typed.quantity,
        cash: typed.cash,
        operation_group_id: typed.operation_group_id,
        operation_id: typed.operation_id,
        note: typed.note,
    };
    Ok((found, entry))
}
