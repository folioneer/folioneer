//! The sides of transfers in an account: placed, removed, and their cost following the
//! sending account's (TRF).

use super::*;

impl Account {
    /// The parts of the transfer `transfer_id` this account holds, in replay order.
    pub fn transfer_parts(&self, transfer_id: &str) -> Vec<&Transaction> {
        self.transactions
            .iter()
            .filter(|t| t.transfer_id.as_deref() == Some(transfer_id))
            .collect()
    }

    /// TRF-072 / TRF-074 — places the side of the cash transfer `transfer_id` this account
    /// holds: `side` replaces the one it had here, whose identity it keeps (none for a new
    /// transfer). The cash is replayed under the guard, the side a debit or a credit of its
    /// day (TRF-073); a refusal leaves the account as it was. Returns the side as placed.
    pub fn place_cash_transfer_side(
        &mut self,
        transfer_id: &str,
        mut side: Transaction,
    ) -> StdResult<Transaction, AccountError> {
        let before = self.transactions.clone();
        let mut replaced = self
            .transfer_parts(transfer_id)
            .into_iter()
            .map(|part| (part.id.clone(), part.created_at.clone()));
        let kept = replaced.next();
        let dropped: Vec<String> = replaced.map(|(id, _)| id).collect();
        let corrected = kept.is_some();
        if let Some((id, created_at)) = kept {
            side.id = id;
            side.created_at = created_at;
        }
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        self.transactions.push(side.clone());
        if let Err(refusal) = self.replay_cash_holding() {
            self.transactions = before;
            return Err(refusal);
        }
        self.pending_changes
            .extend(dropped.into_iter().map(AccountChange::TransactionDeleted));
        self.pending_changes.push(if corrected {
            AccountChange::TransactionUpdated(side.clone())
        } else {
            AccountChange::TransactionInserted(side.clone())
        });
        Ok(side)
    }

    /// TRF-020/021/030 — places the parts of a transfer this account holds: `parts` replace
    /// those `transfer_id` had here (none for a new transfer). A part whose id it had is
    /// updated, a new one inserted, one no longer among `parts` deleted. The holding is
    /// replayed with the invariants enforced — what is held at each later date stays held
    /// (TRF-010, TRF-012, TRF-030) — and each transfer out takes the cost it moves; a
    /// refusal leaves the account as it was. Returns the parts as placed.
    pub fn place_transfer_parts(
        &mut self,
        transfer_id: &str,
        asset_id: &str,
        parts: Vec<Transaction>,
    ) -> Result<Vec<Transaction>> {
        Self::ensure_tradable(asset_id)?;
        let before = self.transactions.clone();
        let previous: Vec<String> = self
            .transfer_parts(transfer_id)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        // TRF-010 / TRF-012 — what a transfer out and its fee take is held just before
        // them, the transfer itself left out.
        let taken: i64 = parts
            .iter()
            .filter(|t| {
                matches!(
                    t.transaction_type,
                    TransactionType::TransferOut | TransactionType::WriteOff
                )
            })
            .map(|t| t.quantity)
            .sum();
        if let Some(date) = parts.first().map(|t| t.date.clone()) {
            if taken > 0 {
                let others: Vec<Transaction> = self
                    .transactions
                    .iter()
                    .filter(|t| t.transfer_id.as_deref() != Some(transfer_id))
                    .cloned()
                    .collect();
                let held = Self::quantity_held_as_of(&others, asset_id, &date);
                Self::ensure_held(held, taken)?;
            }
        }
        let unheld_dividends = self.dividends_before_holding(asset_id);
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        self.transactions.extend(parts);
        // DIV-045 — a transfer in moved after a dividend of its asset is refused.
        if let Err(e) = self.ensure_dividends_follow_holding(asset_id, &unheld_dividends) {
            self.transactions = before;
            return Err(e.into());
        }
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map, mut carried) =
            match self.replay_holding_with_lots(asset_id, &pair_txs, Invariants::Enforced) {
                Ok(result) => result,
                Err(e) => {
                    self.transactions = before;
                    return Err(e);
                }
            };
        let mut placed = Vec::new();
        for tx in self
            .transactions
            .iter_mut()
            .filter(|t| t.transfer_id.as_deref() == Some(transfer_id))
        {
            match tx.transaction_type {
                TransactionType::TransferOut => {
                    let cost = pnl_map.get(&tx.id).copied().unwrap_or(0);
                    tx.total_amount = cost;
                    tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
                    tx.carried_lots = carried.remove(&tx.id).unwrap_or_default();
                }
                TransactionType::WriteOff => tx.realized_pnl = pnl_map.get(&tx.id).copied(),
                _ => {}
            }
            placed.push(tx.clone());
        }
        for id in &previous {
            if !placed.iter().any(|t| &t.id == id) {
                self.pending_changes
                    .push(AccountChange::TransactionDeleted(id.clone()));
            }
        }
        for tx in &placed {
            self.pending_changes.push(if previous.contains(&tx.id) {
                AccountChange::TransactionUpdated(tx.clone())
            } else {
                AccountChange::TransactionInserted(tx.clone())
            });
        }
        self.refresh_leaving(asset_id, &pnl_map, transfer_id);
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(placed)
    }

    /// TRF-040 / TRF-075 — removes the parts of the transfer `transfer_id` this account holds
    /// and replays the holding — for a cash transfer, the cash — with the invariants
    /// enforced: a later sale, write-off, management fee, transfer out or debit left short
    /// refuses it, the account left as it was.
    pub fn remove_transfer_parts(&mut self, transfer_id: &str) -> Result<()> {
        let Some(asset_id) = self
            .transfer_parts(transfer_id)
            .first()
            .map(|t| t.asset_id.clone())
        else {
            return Ok(());
        };
        let before = self.transactions.clone();
        let removed: Vec<String> = self
            .transfer_parts(transfer_id)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        // TRF-075 — a cash transfer's side leaves the cash line: the cash is replayed under
        // the guard, and a later debit left short refuses the removal (TRF-073).
        if crate::core::cash::is_cash_asset(&asset_id) {
            self.transactions
                .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
            if let Err(refusal) = self.replay_cash_holding() {
                self.transactions = before;
                return Err(refusal.into());
            }
            for id in removed {
                self.pending_changes
                    .push(AccountChange::TransactionDeleted(id));
            }
            return Ok(());
        }
        let unheld_dividends = self.dividends_before_holding(&asset_id);
        self.transactions
            .retain(|t| t.transfer_id.as_deref() != Some(transfer_id));
        // DIV-045 — removing the transfer in that first brought the asset in is refused
        // while a dividend of it is dated after.
        if let Err(e) = self.ensure_dividends_follow_holding(&asset_id, &unheld_dividends) {
            self.transactions = before;
            return Err(e.into());
        }
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        if pair_txs.is_empty() {
            self.holdings
                .retain(|h| !(h.account_id == self.id && h.asset_id == asset_id));
            self.pending_changes.push(AccountChange::HoldingDeleted {
                account_id: self.id.clone(),
                asset_id: asset_id.clone(),
            });
        } else {
            let (holding, pnl_map) = match self.recalculate_holding(&asset_id, &pair_txs) {
                Ok(result) => result,
                Err(e) => {
                    self.transactions = before;
                    return Err(e);
                }
            };
            self.refresh_leaving(&asset_id, &pnl_map, transfer_id);
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        for id in removed {
            self.pending_changes
                .push(AccountChange::TransactionDeleted(id));
        }
        Ok(())
    }

    /// TRF-025 / CBM-024 (e) — gives every transfer out of this account the cost and the lots
    /// the replay now moves: a write that changed the average price, or the lots taken, before
    /// one re-costs it. Returns the transfers that moved, with their cost and lots, for their
    /// transfers in to follow.
    pub fn restate_transfers_out(&mut self) -> Vec<(String, i64, Vec<CarriedLot>)> {
        // TRF-070 — a cash transfer moves no cost: its transfer out is never re-costed.
        let assets: std::collections::BTreeSet<String> = self
            .transactions
            .iter()
            .filter(|t| {
                t.transaction_type == TransactionType::TransferOut && !t.is_cash_transfer_side()
            })
            .map(|t| t.asset_id.clone())
            .collect();
        let mut moved = Vec::new();
        for asset_id in assets {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let Ok(mut replayed) = Self::replay_pair(&pair_txs, self.cost_basis_method, false)
            else {
                continue;
            };
            for tx in self.transactions.iter_mut().filter(|t| {
                t.asset_id == asset_id && t.transaction_type == TransactionType::TransferOut
            }) {
                let cost = replayed.pnl_map.get(&tx.id).copied().unwrap_or(0);
                let lots = replayed.carried.remove(&tx.id).unwrap_or_default();
                if tx.total_amount != cost || tx.carried_lots != lots {
                    tx.total_amount = cost;
                    tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
                    tx.carried_lots = lots.clone();
                    self.pending_changes
                        .push(AccountChange::TransactionUpdated(tx.clone()));
                    if let Some(transfer_id) = &tx.transfer_id {
                        moved.push((transfer_id.clone(), cost, lots));
                    }
                }
            }
        }
        moved
    }

    /// ACC-061B / CBM-024 (f) — whether this account is archived and its transfer in of
    /// `transfer_id`, recorded before its sides carried lots, keeps its cost at `sending_cost`:
    /// only its lots would be written.
    pub fn leaves_without_lots(&self, transfer_id: &str, sending_cost: i64) -> bool {
        self.archived
            && self.transactions.iter().any(|t| {
                t.transfer_id.as_deref() == Some(transfer_id)
                    && t.transaction_type == TransactionType::TransferIn
                    && t.carried_lots.is_empty()
                    && t.total_amount == converted_cost(sending_cost, t.exchange_rate)
            })
    }

    /// CBM-024 (f) — the transfers out of `transfer_ids` carry no lot, as their other side.
    pub fn forget_lots_of(&mut self, transfer_ids: &[String]) {
        for tx in self.transactions.iter_mut().filter(|t| {
            t.transaction_type == TransactionType::TransferOut
                && !t.carried_lots.is_empty()
                && t.transfer_id
                    .as_ref()
                    .is_some_and(|id| transfer_ids.contains(id))
        }) {
            tx.carried_lots = Vec::new();
            self.pending_changes
                .push(AccountChange::TransactionUpdated(tx.clone()));
        }
    }

    /// TRF-025 / CBM-024 — gives the transfer in of `transfer_id` the cost and the lots its
    /// transfer out now moves, converted at its recorded rate (TRF-022), and replays the
    /// receiving holding. What does not move them leaves the account as it was; `false` when
    /// it has none here.
    pub fn recost_transfer_in(
        &mut self,
        transfer_id: &str,
        sending_cost: i64,
        sending_lots: &[CarriedLot],
    ) -> Result<bool> {
        let Some(tx) = self.transactions.iter_mut().find(|t| {
            t.transfer_id.as_deref() == Some(transfer_id)
                && t.transaction_type == TransactionType::TransferIn
        }) else {
            return Ok(false);
        };
        let cost = converted_cost(sending_cost, tx.exchange_rate);
        let lots = received_lots(sending_lots, tx.exchange_rate, cost);
        if tx.total_amount == cost && tx.carried_lots == lots {
            return Ok(true);
        }
        tx.total_amount = cost;
        tx.unit_price = Transaction::unit_cost(cost, tx.quantity);
        tx.carried_lots = lots;
        let asset_id = tx.asset_id.clone();
        self.pending_changes
            .push(AccountChange::TransactionUpdated(tx.clone()));
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map) = self.recalculate_holding(&asset_id, &pair_txs)?;
        self.refresh_leaving(&asset_id, &pnl_map, transfer_id);
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        Ok(true)
    }
}
