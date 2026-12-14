use super::Transaction;
use std::cmp::Ordering;

impl Transaction {
    /// TRX-036 — its place among an account's transactions: by date, then by the moment it was
    /// entered, then, for two of one moment, by identifier.
    pub fn replay_order(&self, other: &Transaction) -> Ordering {
        (&self.date, &self.created_at, &self.id).cmp(&(&other.date, &other.created_at, &other.id))
    }
}

#[cfg(test)]
#[path = "replay_order_tests.rs"]
mod tests;
