//! What the window sends of a Fraction, read as the core takes it.

use super::api::FractionDTO;
use crate::context::account::{date_entered, AccountError, FractionEntry};
use crate::shared::domain::quantity::stored_quantity;

impl FractionDTO {
    /// The Fraction as the core takes it, its quantity read from its decimal text.
    pub(super) fn read(self) -> Result<(String, FractionEntry), AccountError> {
        let quantity = stored_quantity(&self.asset_id, &self.quantity)?;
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
