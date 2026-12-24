use super::{Transaction, TransactionType};

/// What a purchase recorded without its rate holds (FXR-043).
const RATE_OF_ONE: i64 = 1_000_000;

impl Transaction {
    /// FXR-038 / FXR-043 — the rate this purchase between two currencies gives (micro-units):
    /// none on another transaction, and none at exactly one.
    pub fn purchase_rate(&self) -> Option<i64> {
        (self.transaction_type == TransactionType::Purchase && self.exchange_rate != RATE_OF_ONE)
            .then_some(self.exchange_rate)
    }
}

#[cfg(test)]
#[path = "purchase_rate_tests.rs"]
mod tests;
