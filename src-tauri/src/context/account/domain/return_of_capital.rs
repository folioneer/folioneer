//! A return of capital: capital an asset pays back to its holder, entered as the total
//! received in the asset's currency or in the account's (ROC).

use super::share_exchange::RATE_OF_ONE;
use super::{Transaction, TransactionType};
use crate::context::account::domain::EntryDate;
use crate::context::account::error::AccountError;
use crate::shared::domain::amount::saturate;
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

/// ROC-010 — what a return of capital is recorded or corrected with: its date, the total
/// received, the rate from that total's currency to the account's, and its note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnOfCapitalTerms {
    pub(crate) date: EntryDate,
    pub(crate) received_amount: i64,
    pub(crate) exchange_rate: i64,
    pub(crate) note: Option<String>,
}

impl ReturnOfCapitalTerms {
    /// The terms as given; `Transaction::return_of_capital` checks them.
    pub fn new(
        date: EntryDate,
        received_amount: i64,
        exchange_rate: i64,
        note: Option<String>,
    ) -> Self {
        Self {
            date,
            received_amount,
            exchange_rate,
            note,
        }
    }
}

impl Transaction {
    /// ROC-010 / ROC-020 — a return of capital of `asset_id`: the total received, in
    /// `received_currency`, crediting `floor(total received × rate)` in the account's
    /// currency. No quantity, no price, no fees; what goes beyond cost is the replay's to
    /// give (ROC-021).
    pub(crate) fn return_of_capital(
        account_id: String,
        asset_id: String,
        received_currency: String,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Self, AccountError> {
        if terms.received_amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        if terms.exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        let mut transaction = Self::new(
            account_id,
            asset_id,
            TransactionType::ReturnOfCapital,
            terms.date,
            terms.received_amount,
            0,
            terms.exchange_rate,
            0,
            Self::cash_credited(terms.received_amount, terms.exchange_rate),
            terms.note,
            None,
        )?;
        transaction.received_currency = Some(received_currency);
        Ok(transaction)
    }

    /// ROC-030 — a return of capital rebuilt under the identity of `corrected`, the one it
    /// corrects, checked as `return_of_capital` checks it.
    pub(crate) fn return_of_capital_correcting(
        corrected: &Transaction,
        received_currency: String,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Self, AccountError> {
        let mut transaction = Self::return_of_capital(
            corrected.account_id.clone(),
            corrected.asset_id.clone(),
            received_currency,
            terms,
        )?;
        transaction.id = corrected.id.clone();
        transaction.created_at = corrected.created_at.clone();
        transaction.operation_group_id = corrected.operation_group_id.clone();
        Ok(transaction)
    }

    /// ROC-020 — the cash a return of capital credits: its total received at its rate,
    /// rounded down. Saturated, never wrapped: a total past the limit is refused (TRX-020).
    fn cash_credited(received_amount: i64, exchange_rate: i64) -> i64 {
        saturate(received_amount as i128 * exchange_rate as i128 / RATE_OF_ONE as i128)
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
