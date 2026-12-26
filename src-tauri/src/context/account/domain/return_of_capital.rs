//! A return of capital: capital an asset pays back to its holder, entered as the total
//! received in the asset's currency or in the account's (ROC).

use super::{PaymentTerms, Transaction, TransactionType};
use crate::context::account::error::AccountError;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

/// ROC-050 — what the replay computes at a return of capital's place: with what the
/// transaction stores, its raw values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ReturnOfCapitalFigures {
    /// The quantity held at its place, as decimal text.
    pub quantity_held: String,
    /// The holding's cost just before it, in the account's currency (micro-units).
    pub cost_before: i64,
    /// The cost it took (micro-units).
    pub cost_lowered: i64,
    /// ROC-022 — under FIFO, each lot it lowered, oldest first; none under the weighted
    /// average.
    pub lots: Vec<LoweredLot>,
}

/// ROC-022 — a lot a return of capital lowered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct LoweredLot {
    /// The date the lot was acquired on.
    #[specta(type = String)]
    pub acquired_on: Date,
    /// The cost the return of capital took from it (micro-units).
    pub cost_lowered: i64,
}

impl Transaction {
    /// ROC-010 / ROC-020 — a return of capital of `asset_id`: its total received in its own
    /// field with its currency, crediting it at its rate in the account's. No quantity, no
    /// price, no fees; what goes beyond cost is the replay's to give (ROC-021).
    pub(crate) fn return_of_capital(
        account_id: String,
        asset_id: String,
        terms: PaymentTerms,
    ) -> Result<Self, AccountError> {
        terms.ensure_positive()?;
        let total_amount = terms.amount_credited();
        let mut transaction = Self::new(
            account_id,
            asset_id,
            TransactionType::ReturnOfCapital,
            terms.date,
            terms.amount,
            0,
            terms.paid_in.exchange_rate,
            0,
            total_amount,
            terms.note,
            None,
        )?;
        transaction.received_currency = Some(terms.paid_in.currency);
        Ok(transaction)
    }

    /// Sets the two fields a row stores of a return of capital.
    pub(crate) fn with_received(mut self, amount: Option<i64>, currency: Option<String>) -> Self {
        self.received_amount = amount;
        self.received_currency = currency;
        self
    }
}

#[cfg(test)]
#[path = "return_of_capital_tests.rs"]
mod tests;
