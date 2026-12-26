//! The realized results stored on an asset's transactions, compared with what the replay gives
//! them: each one that moved is stored again (SEL-033, ROC-025, ROC-031).

use super::*;
use std::collections::HashMap;

impl Account {
    /// The realized P&L of the asset's sales, write-offs and returns of capital, as the replay
    /// `pnl_map` gives them, for every one outside `transfer_id` whose figure moved (SEL-033,
    /// ROC-025). A transfer out is re-costed by `restate_transfers_out`, which tells its
    /// transfer in to follow (TRF-025).
    pub(super) fn refresh_leaving(
        &mut self,
        asset_id: &str,
        pnl_map: &HashMap<String, i64>,
        transfer_id: &str,
    ) {
        for tx in self.transactions.iter_mut().filter(|t| {
            t.asset_id == asset_id
                && t.transfer_id.as_deref() != Some(transfer_id)
                && t.transaction_type.realizes_at_its_place()
        }) {
            let realized = pnl_map.get(&tx.id).copied();
            if tx.realized_pnl != realized {
                tx.realized_pnl = realized;
                self.pending_changes
                    .push(AccountChange::TransactionUpdated(tx.clone()));
            }
        }
    }

    /// ROC-031 — gives every return of capital of this account the return beyond cost the
    /// replay now gives it: a write that left it with another cost, or with less held, at its
    /// place moves it. The replays tolerate a ledger already inconsistent.
    pub fn restate_returns_of_capital(&mut self) {
        for asset_id in self.assets_paid_back() {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let Ok(replayed) = Self::replay_pair(&pair_txs, self.cost_basis_method, false) else {
                continue;
            };
            for tx in self.transactions.iter_mut().filter(|t| {
                t.asset_id == asset_id && t.transaction_type == TransactionType::ReturnOfCapital
            }) {
                let beyond_cost = replayed.pnl_map.get(&tx.id).copied();
                if tx.realized_pnl != beyond_cost {
                    tx.realized_pnl = beyond_cost;
                    self.pending_changes
                        .push(AccountChange::TransactionUpdated(tx.clone()));
                }
            }
        }
    }

    /// The assets of this account's returns of capital, in a stable order.
    fn assets_paid_back(&self) -> BTreeSet<String> {
        self.transactions
            .iter()
            .filter(|t| t.transaction_type == TransactionType::ReturnOfCapital)
            .map(|t| t.asset_id.clone())
            .collect()
    }
}
