//! The making of a dividend, with the currency its amount is in (DIV); a return of capital's
//! currency is said, checked and kept by the same rules (ROC-010).

use super::{Transaction, TransactionType};
use crate::context::account::domain::share_exchange::RATE_OF_ONE;
use crate::context::account::domain::EntryDate;
use crate::context::account::error::AccountError;
use crate::shared::domain::amount::saturate;

/// An amount an asset paid, as it is given: a dividend's, or a return of capital's total
/// received. `Account::paid_in` checks its currency and its rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmountPaid {
    /// The amount, in the currency said (micro-units).
    pub amount: i64,
    /// The currency said, the asset's or the account's; none needs to be said when they are
    /// the same (DIV-029).
    pub currency: Option<String>,
    /// The rate given from the asset's currency to the account's (micro-units).
    pub exchange_rate: Option<i64>,
}

impl AmountPaid {
    /// The amount as given.
    pub fn new(amount: i64, currency: Option<String>, exchange_rate: Option<i64>) -> Self {
        Self {
            amount,
            currency,
            exchange_rate,
        }
    }
}

/// DIV-029 — the currency an amount paid is in, checked, and its rate to the account's
/// currency (micro-units): one in the account's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidIn {
    pub(crate) currency: String,
    pub(crate) exchange_rate: i64,
}

impl PaidIn {
    /// An amount in `currency` at `exchange_rate`, as `Account::paid_in` gives them.
    pub fn new(currency: &str, exchange_rate: i64) -> Self {
        Self {
            currency: currency.to_string(),
            exchange_rate,
        }
    }

    /// `paid` taken as it is given, its account or its asset not being there to check it.
    pub(crate) fn unchecked(paid: &AmountPaid) -> Self {
        Self {
            currency: paid.currency.clone().unwrap_or_default(),
            exchange_rate: paid.exchange_rate.unwrap_or(RATE_OF_ONE),
        }
    }
}

/// What a dividend or a return of capital is recorded or corrected with: its date, the
/// amount paid, its currency and its rate as checked, and its note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentTerms {
    pub(crate) date: EntryDate,
    pub(crate) amount: i64,
    pub(crate) paid_in: PaidIn,
    pub(crate) note: Option<String>,
}

impl PaymentTerms {
    /// The terms as given; the transaction they make checks them.
    pub fn new(date: EntryDate, amount: i64, paid_in: PaidIn, note: Option<String>) -> Self {
        Self {
            date,
            amount,
            paid_in,
            note,
        }
    }

    /// DIV-021 / ROC-010 — the amount and its rate are strictly positive.
    pub(crate) fn ensure_positive(&self) -> Result<(), AccountError> {
        if self.amount <= 0 {
            return Err(AccountError::AmountNotPositive);
        }
        if self.paid_in.exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        Ok(())
    }

    /// DIV-022 / ROC-020 — the cash credited: the amount at its rate, rounded down.
    pub(crate) fn amount_credited(&self) -> i64 {
        amount_credited(self.amount, self.paid_in.exchange_rate)
    }
}

/// DIV-022 — `amount` at `exchange_rate`, rounded down. Saturated, never wrapped: a total
/// past the limit is refused (TRX-020).
fn amount_credited(amount: i64, exchange_rate: i64) -> i64 {
    saturate(amount as i128 * exchange_rate as i128 / RATE_OF_ONE as i128)
}

impl Transaction {
    /// DIV-023 — a dividend of `asset_id`, the paying asset: its amount in its own field with
    /// its currency, crediting it at its rate in the account's. No fees, no realized result
    /// (DIV-024).
    pub fn dividend(
        account_id: String,
        asset_id: String,
        terms: PaymentTerms,
    ) -> Result<Self, AccountError> {
        terms.ensure_positive()?;
        let total_amount = terms.amount_credited();
        let mut transaction = Self::new(
            account_id,
            asset_id,
            TransactionType::Dividend,
            terms.date,
            terms.amount,
            RATE_OF_ONE,
            terms.paid_in.exchange_rate,
            0,
            total_amount,
            terms.note,
            None,
        )?;
        transaction.dividend_currency = Some(terms.paid_in.currency);
        Ok(transaction)
    }

    /// DIV-040 / ROC-030 — this dividend or return of capital rebuilt with `terms` under its
    /// own identity, checked as a recording is; any other type is refused as not found.
    pub(crate) fn payment_corrected(&self, terms: PaymentTerms) -> Result<Self, AccountError> {
        let (account_id, asset_id) = (self.account_id.clone(), self.asset_id.clone());
        let mut corrected = match self.transaction_type {
            TransactionType::Dividend => Self::dividend(account_id, asset_id, terms)?,
            TransactionType::ReturnOfCapital => {
                Self::return_of_capital(account_id, asset_id, terms)?
            }
            _ => return Err(AccountError::TransactionNotFound),
        };
        corrected.id = self.id.clone();
        corrected.created_at = self.created_at.clone();
        corrected.operation_group_id = self.operation_group_id.clone();
        Ok(corrected)
    }

    /// AGT-081 — the currency of the amount a dividend or a return of capital paid; `None`
    /// for every other type.
    pub(crate) fn payment_currency(&self) -> Option<&str> {
        match self.transaction_type {
            TransactionType::Dividend => self.dividend_currency.as_deref(),
            TransactionType::ReturnOfCapital => self.received_currency.as_deref(),
            _ => None,
        }
    }

    /// DIV-040 — `given` completed for a correction of this payment, in an account in
    /// `account_currency`: no currency said keeps the recorded one, and its rate with it when
    /// none is given. A currency that changes brings no recorded rate, and the account's has
    /// none to keep; another than one recorded within one currency is kept, to be refused as
    /// recording it would be (DIV-022A).
    pub(crate) fn payment_completed(
        &self,
        given: AmountPaid,
        account_currency: &str,
    ) -> AmountPaid {
        let recorded = self.payment_currency();
        let currency = given.currency.or(recorded.map(str::to_string));
        let none_to_keep = recorded == Some(account_currency) && self.exchange_rate == RATE_OF_ONE;
        let keeps_its_rate = currency.as_deref() == recorded && !none_to_keep;
        AmountPaid {
            exchange_rate: given
                .exchange_rate
                .or(keeps_its_rate.then_some(self.exchange_rate)),
            currency,
            ..given
        }
    }

    /// Sets the two fields a row stores of a dividend.
    pub(crate) fn with_dividend(mut self, amount: Option<i64>, currency: Option<String>) -> Self {
        self.dividend_amount = amount;
        self.dividend_currency = currency;
        self
    }
}

#[cfg(test)]
#[path = "dividend_tests.rs"]
mod tests;
