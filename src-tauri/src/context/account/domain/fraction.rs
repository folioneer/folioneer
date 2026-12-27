//! The Fraction recorded with its operation (FRA-024, FRA-025).

use crate::context::account::domain::EntryDate;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context::account::error::AccountError;

/// FRA-024 — the fraction given with a split, free shares or a share exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionPart {
    /// The fraction sold, below one share (FRA-010).
    pub quantity: i64,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The day it was paid; the operation's date when none.
    pub date: Option<EntryDate>,
}

impl FractionPart {
    /// FRA-024A — the whole entitlement: what was delivered — none at all, or more — and the
    /// fraction; a negative quantity delivered is refused.
    pub(crate) fn entitlement(&self, delivered: i64) -> Result<i64, AccountError> {
        if delivered < 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        delivered
            .checked_add(self.quantity)
            .ok_or(AccountError::QuantityOutOfRange)
    }

    /// The Fraction of the operation in `operation_group_id`, of `asset_id`, paid on
    /// `paid_on`: it carries no note (FRA-024).
    pub(crate) fn sold_on(
        &self,
        asset_id: String,
        paid_on: EntryDate,
        operation_group_id: &str,
    ) -> FractionSale {
        FractionSale {
            asset_id,
            date: paid_on,
            quantity: self.quantity,
            cash: self.cash,
            operation_group_id: Some(operation_group_id.to_string()),
            note: None,
        }
    }
}

/// FRA-010 / FRA-012 — a Fraction as the account places it: in an operation group, or in none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionSale {
    /// The asset whose fraction was sold.
    pub asset_id: String,
    /// The day it was paid.
    pub date: EntryDate,
    /// The fraction sold, below one share (quantity units).
    pub quantity: i64,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The operation group it joins, if any (FRA-012).
    pub operation_group_id: Option<String>,
    /// Optional note.
    pub note: Option<String>,
}

/// FRA-024 — a split recorded with its Fraction (SPL-010): its factor gives the whole
/// entitlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitEntry {
    /// The split asset.
    pub asset_id: String,
    /// The date.
    pub date: EntryDate,
    /// The factor (micro-units).
    pub factor: i64,
    /// The note.
    pub note: Option<String>,
}

/// FRA-024 — free shares recorded with their Fraction, as delivered (FSD-021, FRA-024A).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeSharesEntry {
    /// The distributing asset.
    pub asset_id: String,
    /// The date.
    pub date: EntryDate,
    /// The shares delivered, the fraction left out.
    pub delivered: i64,
    /// The note.
    pub note: Option<String>,
}

/// FRA-025 / FRA-025A — a Fraction as recording it, with its operation or alone, would make it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FractionView {
    /// The fraction sold, as decimal text (TRX-024B).
    pub quantity: String,
    /// The day it was paid.
    #[specta(type = String)]
    pub date: Date,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The cost of the fraction taken (FRA-021), in the account's currency (micro-units).
    pub cost: i64,
    /// The cash credited minus that cost (micro-units).
    pub realized_pnl: i64,
    /// What the account holds of the asset on the Fraction's date once it is replayed, as
    /// decimal text (TRX-024B).
    pub held_after: String,
    /// FRA-024A — what its operation brings in, as decimal text: free shares' and an
    /// exchange's whole entitlement of the Fraction's asset; none for a split, whose factor
    /// gives it, and for a Fraction alone in no group.
    pub brought_in: Option<String>,
}

/// FRA-010 / FRA-013 — a Fraction recorded on its own, as a surface sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FractionEntry {
    /// The asset whose fraction was sold.
    pub asset_id: String,
    /// The day it was paid.
    pub date: EntryDate,
    /// The fraction sold, below one share (quantity units).
    pub quantity: i64,
    /// The cash credited, in the account's currency (micro-units).
    pub cash: i64,
    /// The operation group it joins, if any (FRA-013).
    pub operation_group_id: Option<String>,
    /// The operation it names instead of a group, if any: that line's id (FRA-013A).
    pub operation_id: Option<String>,
    /// Optional note.
    pub note: Option<String>,
}

impl FractionEntry {
    /// The Fraction as the account places it, in `operation_group_id`'s group or in none.
    pub(crate) fn sold_in(self, operation_group_id: Option<String>) -> FractionSale {
        FractionSale {
            asset_id: self.asset_id,
            date: self.date,
            quantity: self.quantity,
            cash: self.cash,
            operation_group_id,
            note: self.note,
        }
    }
}

#[cfg(test)]
#[path = "fraction_tests.rs"]
mod tests;
