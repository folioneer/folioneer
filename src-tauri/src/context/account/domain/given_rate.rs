use super::share_exchange::RATE_OF_ONE;
use super::{Transaction, TransactionType};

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

    /// TRX-014 / TRX-051 — the rate a correction giving none keeps: the recorded one; an
    /// opening balance kept without a rate between two currencies has none to keep (FXR-043).
    pub(crate) fn rate_kept(&self) -> Option<i64> {
        match self.transaction_type {
            TransactionType::OpeningBalance => self.given_rate(),
            _ => Some(self.exchange_rate),
        }
    }
}

#[cfg(test)]
#[path = "given_rate_tests.rs"]
mod tests;
