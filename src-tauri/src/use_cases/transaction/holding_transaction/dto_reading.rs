//! What the window sends, read as the core takes it: a quantity's decimal text, a Fraction
//! and a transaction draft, and the operation's line of a group recorded with its Fraction.

use super::api::{FractionDTO, TransactionDraftDTO};
use super::{DraftKind, TransactionDraft};
use crate::context::account::{date_entered, AccountError, FractionEntry, TransactionView};
use crate::shared::domain::quantity::{
    read_scaled, stored_non_cash_quantity, stored_quantity, MONEY_DECIMALS,
};

/// TRX-024B — a quantity the window sent as decimal text, as stored.
pub(super) fn read_quantity(asset_id: &str, text: &str) -> Result<i64, AccountError> {
    Ok(stored_quantity(asset_id, text)?)
}

impl FractionDTO {
    /// The Fraction as the core takes it, its quantity read from its decimal text.
    pub(super) fn read(self) -> Result<(String, FractionEntry), AccountError> {
        let quantity = read_quantity(&self.asset_id, &self.quantity)?;
        Ok((
            self.account_id,
            FractionEntry {
                asset_id: self.asset_id,
                date: date_entered(&self.date)?,
                quantity,
                cash: self.cash,
                operation_group_id: self.operation_group_id,
                operation_id: self.operation_id,
                note: self.note,
            },
        ))
    }
}

/// The operation's line of a group recorded with its Fraction (FRA-024).
pub(super) fn first_line(
    lines: &[crate::context::account::Transaction],
) -> Result<TransactionView, AccountError> {
    lines.first().map(TransactionView::from).ok_or_else(|| {
        tracing::error!(target: crate::core::logger::BACKEND, "BUG: a group recorded without its operation's line");
        AccountError::DatabaseError
    })
}

impl TransactionDraftDTO {
    pub(super) fn into_draft(self) -> Result<TransactionDraft, AccountError> {
        let quantity = match self.kind {
            DraftKind::Dividend => read_scaled(&self.quantity, MONEY_DECIMALS)?,
            DraftKind::Purchase | DraftKind::Sell => stored_non_cash_quantity(&self.quantity)?,
        };
        Ok(TransactionDraft {
            kind: self.kind,
            account_id: self.account_id,
            asset_id: self.asset_id,
            date: self.date,
            quantity,
            entered: self.entered,
            correcting: self.correcting,
        })
    }
}
