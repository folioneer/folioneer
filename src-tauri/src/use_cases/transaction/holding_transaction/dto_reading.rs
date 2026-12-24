//! What the window sends, read as the core takes it: a quantity's decimal text and a
//! Fraction, and the operation's line of a group recorded with its Fraction.

use super::api::FractionDTO;
use crate::context::account::{date_entered, AccountError, FractionEntry, TransactionView};
use crate::shared::domain::quantity::stored_quantity;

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
