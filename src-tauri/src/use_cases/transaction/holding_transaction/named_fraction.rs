//! A Fraction recorded by what an AI agent named (AGT-063A, AGT-065D): with the split or
//! the free shares it comes from, or on its own; the account and the asset found by name,
//! every line marked as the agent's in the same write, and its preview.

use crate::context::account::{
    AccountError, AgentRecording, FractionEntry, FractionPart, FractionView, Transaction,
};

use super::error::{FreeSharesError, SplitError};
use super::named_recording::{not_recorded, refusal_from_free_shares, refusal_from_split};
use super::named_request::Recording;
use super::orchestrator::{HoldingTransactionUseCase, SplitSize};
use crate::use_cases::transaction::shared::NamedTarget;
use crate::use_cases::transaction::shared::{
    refusal_from_account, refusal_from_lookup, Recorded, Refusal,
};

/// AGT-063A — free shares or a split recorded with their Fraction: every line, then the
/// account and the asset as found.
#[derive(Debug, Clone)]
pub struct RecordedLines {
    /// The operation's line, then the Fraction.
    pub lines: Vec<Transaction>,
    /// The account's name as stored.
    pub account_name: String,
    /// The account's currency.
    pub currency: String,
    /// The asset's reference.
    pub asset_reference: String,
}

/// AGT-065D — a Fraction recorded on its own, as an AI agent names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionByName {
    /// The account's name as typed.
    pub account: String,
    /// The asset's name or reference as typed.
    pub asset: String,
    /// The day it was paid, or `None` for today.
    pub date: Option<String>,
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

/// AGT-063A — a fraction given with a recording other than a split or free shares.
fn not_with_a_fraction() -> Refusal {
    Refusal {
        code: "InvalidArguments".to_string(),
        message: "a fraction comes with a split or free shares".to_string(),
    }
}

impl HoldingTransactionUseCase {
    /// AGT-063A — free shares or a split, `command`, recorded with `fraction` as an AI
    /// agent's: the account and the asset found by name, every line marked in the same write.
    pub async fn record_with_fraction_named_by_agent(
        &self,
        command: Recording,
        fraction: FractionPart,
        today: &str,
        mark: &AgentRecording,
    ) -> Result<RecordedLines, Refusal> {
        let is_mark_failure = |error: &AccountError| matches!(error, AccountError::DatabaseError);
        let (found, lines) = match command {
            Recording::FreeShares(free_shares) => {
                let found = self
                    .find_by_name(&free_shares.account, &free_shares.asset)
                    .await
                    .map_err(|error| refusal_from_lookup(&error))?;
                let lines = self
                    .record_free_shares_with_fraction_by_agent(
                        &found.account_id,
                        found.asset_id.clone(),
                        free_shares.date.unwrap_or_else(|| today.to_string()),
                        free_shares.quantity,
                        free_shares.note,
                        fraction,
                        mark,
                    )
                    .await
                    .map_err(|error| match &error {
                        FreeSharesError::Account(account) if is_mark_failure(account) => {
                            not_recorded()
                        }
                        _ => refusal_from_free_shares(&error),
                    })?;
                (found, lines)
            }
            Recording::Split(split) => {
                let found = self
                    .find_by_name(&split.account, &split.asset)
                    .await
                    .map_err(|error| refusal_from_lookup(&error))?;
                let factor = SplitSize::Ratio {
                    new: Some(split.new),
                    old: Some(split.old),
                }
                .factor()
                .map_err(|error| refusal_from_account(&error))?;
                let lines = self
                    .record_split_with_fraction_by_agent(
                        &found.account_id,
                        found.asset_id.clone(),
                        split.date.unwrap_or_else(|| today.to_string()),
                        factor,
                        split.note,
                        fraction,
                        mark,
                    )
                    .await
                    .map_err(|error| match &error {
                        SplitError::Account(account) if is_mark_failure(account) => not_recorded(),
                        _ => refusal_from_split(&error),
                    })?;
                (found, lines)
            }
            _ => return Err(not_with_a_fraction()),
        };
        Ok(RecordedLines {
            lines,
            account_name: found.account_name,
            currency: found.currency,
            asset_reference: found.asset_reference,
        })
    }

    /// AGT-072 / FRA-025 — the Fraction `record_with_fraction_named_by_agent` would record,
    /// nothing written; with the account and the asset as found.
    pub async fn preview_with_fraction_named(
        &self,
        command: Recording,
        fraction: FractionPart,
        today: &str,
    ) -> Result<(FractionView, NamedTarget), Refusal> {
        match command {
            Recording::FreeShares(free_shares) => {
                let found = self
                    .find_by_name(&free_shares.account, &free_shares.asset)
                    .await
                    .map_err(|error| refusal_from_lookup(&error))?;
                let view = self
                    .preview_free_shares_with_fraction(
                        &found.account_id,
                        found.asset_id.clone(),
                        free_shares.date.unwrap_or_else(|| today.to_string()),
                        free_shares.quantity,
                        fraction,
                    )
                    .await
                    .map_err(|error| refusal_from_free_shares(&error))?;
                Ok((view, found))
            }
            Recording::Split(split) => {
                let found = self
                    .find_by_name(&split.account, &split.asset)
                    .await
                    .map_err(|error| refusal_from_lookup(&error))?;
                let factor = SplitSize::Ratio {
                    new: Some(split.new),
                    old: Some(split.old),
                }
                .factor()
                .map_err(|error| refusal_from_account(&error))?;
                let view = self
                    .preview_split_with_fraction(
                        &found.account_id,
                        found.asset_id.clone(),
                        split.date.unwrap_or_else(|| today.to_string()),
                        factor,
                        fraction,
                    )
                    .await
                    .map_err(|error| refusal_from_split(&error))?;
                Ok((view, found))
            }
            _ => Err(not_with_a_fraction()),
        }
    }

    /// AGT-065D — a Fraction on its own recorded as an AI agent's, its account and asset found
    /// by name, its mark written with it.
    pub async fn record_fraction_named_by_agent(
        &self,
        typed: FractionByName,
        today: &str,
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
        today: &str,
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
        today: &str,
    ) -> Result<(NamedTarget, FractionEntry), Refusal> {
        let found = self
            .find_by_name(&typed.account, &typed.asset)
            .await
            .map_err(|error| refusal_from_lookup(&error))?;
        let entry = FractionEntry {
            asset_id: found.asset_id.clone(),
            date: typed.date.unwrap_or_else(|| today.to_string()),
            quantity: typed.quantity,
            cash: typed.cash,
            operation_group_id: typed.operation_group_id,
            operation_id: typed.operation_id,
            note: typed.note,
        };
        Ok((found, entry))
    }
}
