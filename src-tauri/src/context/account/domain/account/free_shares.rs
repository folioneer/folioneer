//! Free shares in an account: applied, and held just before their date (FSD).

use super::*;

impl Account {
    /// Aggregate-root method: applies a pre-built FreeShares transaction to this
    /// account (FSD-022). The transaction must have been built via
    /// `Transaction::free_shares`. Pushes to history, recomputes the distributing
    /// asset's holding (quantity rises at zero cost — the average price dilutes,
    /// FSD-023), and queues the changes. The Cash Holding is never touched
    /// (FSD-022d — a distribution has no cash leg). Refused where the asset was not held just
    /// before it (FSD-011).
    pub fn apply_free_shares(&mut self, tx: Transaction) -> Result<Transaction> {
        self.ensure_free_shares_held(&tx)?;
        self.transactions.push(tx.clone());
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == tx.asset_id)
            .collect();
        let (holding, _) = match self.recalculate_holding(&tx.asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };

        self.pending_changes
            .push(AccountChange::TransactionInserted(tx.clone()));
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(tx)
    }

    /// FSD-011 / FSD-040 — free shares go to who holds the asset: recorded or corrected, they
    /// are refused where nothing of it was held just before them. A change to another
    /// transaction does not ask it, so the replay does not either.
    pub(super) fn ensure_free_shares_held(&self, tx: &Transaction) -> StdResult<(), AccountError> {
        if self.held_just_before(tx) <= 0 {
            return Err(AccountError::FreeSharesNotHeld);
        }
        Ok(())
    }

    /// The quantity of the asset of `tx` held just before it in the replay order, itself left
    /// out (SEL-030, FSD-011).
    pub(super) fn held_just_before(&self, tx: &Transaction) -> i64 {
        let before: Vec<Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.id != tx.id && t.asset_id == tx.asset_id && t.replay_order(tx).is_lt())
            .cloned()
            .collect();
        Self::quantity_held_as_of(&before, &tx.asset_id, tx.date)
    }
}

#[cfg(test)]
#[path = "free_shares_tests.rs"]
mod tests;
