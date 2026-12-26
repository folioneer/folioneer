use super::share_exchange::RATE_OF_ONE;
use super::{EnteredAmount, Transaction, TransactionType};
use crate::context::account::domain::EntryDate;
use crate::context::account::AccountError;

impl EnteredAmount {
    /// The exchange rate and the fees entered.
    pub(crate) fn rate_and_fees(self) -> (i64, i64) {
        match self {
            Self::UnitPrice {
                exchange_rate,
                fees,
                ..
            }
            | Self::Total {
                exchange_rate,
                fees,
                ..
            } => (exchange_rate, fees),
        }
    }

    /// TRX-062 — what a purchase or a sale refuses before its price and its total: its date,
    /// its quantity, its fees, then its rate. Returns the rate and the fees.
    pub(crate) fn rate_and_fees_checked(
        self,
        date: EntryDate,
        quantity: i64,
    ) -> Result<(i64, i64), AccountError> {
        Transaction::validate_date(date)?;
        if quantity <= 0 {
            return Err(AccountError::QuantityNotPositive);
        }
        let (exchange_rate, fees) = self.rate_and_fees();
        if fees < 0 {
            return Err(AccountError::FeesNegative);
        }
        if exchange_rate <= 0 {
            return Err(AccountError::ExchangeRateNotPositive);
        }
        Ok((exchange_rate, fees))
    }
}

/// The rate a correction asks for (TRX-014, TRX-051, DIV-040), and what is left to check of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CorrectedRate {
    /// Taken as it is: a purchase's or a sale's recorded one, whatever it is, and that of a
    /// type whose rate its own rules judge.
    Kept(i64),
    /// Checked as recording it would be.
    Checked(Option<i64>),
    /// An opening balance's: checked as recording it would be, one refused after its figures
    /// (TRX-066).
    CheckedAfterFigures(Option<i64>),
}

impl Transaction {
    /// FXR-038 / FXR-043 — the rate a purchase or an opening balance between two currencies
    /// gives (micro-units): none on another transaction, and none at exactly one, which is
    /// how those recorded without their rate were kept.
    pub fn given_rate(&self) -> Option<i64> {
        (matches!(
            self.transaction_type,
            TransactionType::Purchase | TransactionType::OpeningBalance
        ) && self.exchange_rate != RATE_OF_ONE)
            .then_some(self.exchange_rate)
    }

    /// TRX-014 / TRX-051 — the rate a correction giving `given` asks for: it, else the recorded
    /// one; an opening balance kept without a rate between two currencies has none to keep
    /// (FXR-043).
    pub(crate) fn corrected_rate(&self, given: Option<i64>) -> CorrectedRate {
        let asked = given.unwrap_or(self.exchange_rate);
        match self.transaction_type {
            TransactionType::OpeningBalance => {
                CorrectedRate::CheckedAfterFigures(given.or(self.given_rate()))
            }
            TransactionType::Purchase | TransactionType::Sell if asked != self.exchange_rate => {
                CorrectedRate::Checked(given)
            }
            // DIV-040 / ROC-030 — what an asset pays is checked as a recording of it is.
            TransactionType::Dividend | TransactionType::ReturnOfCapital => {
                CorrectedRate::Checked(Some(asked))
            }
            _ => CorrectedRate::Kept(asked),
        }
    }
}

#[cfg(test)]
#[path = "given_rate_tests.rs"]
mod tests;
