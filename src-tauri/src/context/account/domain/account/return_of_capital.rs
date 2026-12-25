//! A return of capital in an account: applied, corrected, held on its date or before it, and
//! what the replay gives at its place (ROC).

use super::super::return_of_capital::{LoweredLot, ReturnOfCapitalFigures, ReturnOfCapitalTerms};
use super::super::share_exchange::RATE_OF_ONE;
use super::*;
use crate::shared::domain::quantity::non_cash_quantity_text;
use std::collections::HashMap;

impl Account {
    /// ROC-010 / ROC-011 / ROC-020 — records a return of capital of `asset_id`, an asset in
    /// `asset_currency`: refused when the asset was never held on its date or before it; its
    /// holding replayed with the cost lowered and what goes beyond cost realized (ROC-021,
    /// ROC-022), the realized results after it following (ROC-025), and the cash credited.
    pub fn record_return_of_capital(
        &mut self,
        asset_id: String,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Transaction> {
        Self::ensure_tradable(&asset_id)?;
        let received_currency = self.received_currency(terms.exchange_rate, asset_currency);
        let tx =
            Transaction::return_of_capital(self.id.clone(), asset_id, received_currency, terms)?;
        if !Self::held_on_or_before(&self.transactions, &tx.asset_id, tx.date) {
            return Err(AccountError::ReturnOfCapitalBeforeHolding.into());
        }
        let (id, asset_id) = (tx.id.clone(), tx.asset_id.clone());
        self.transactions.push(tx);
        let pair_txs: Vec<&Transaction> = self
            .transactions
            .iter()
            .filter(|t| t.asset_id == asset_id)
            .collect();
        let (holding, pnl_map) = match self.recalculate_holding(&asset_id, &pair_txs) {
            Ok(result) => result,
            Err(e) => {
                self.transactions.pop();
                return Err(e);
            }
        };
        let recorded = self
            .transactions
            .last_mut()
            .ok_or_else(|| anyhow!("BUG: tx list empty after push in account {}", self.id))?;
        recorded.realized_pnl = pnl_map.get(&id).copied();
        let recorded = recorded.clone();
        self.pending_changes
            .push(AccountChange::TransactionInserted(recorded.clone()));
        self.follow_realized_results(&asset_id, &pnl_map, &id);
        self.pending_changes
            .push(AccountChange::HoldingUpserted(holding.clone()));
        self.upsert_holding_in_memory(holding);
        self.replay_cash_holding()?;
        Ok(recorded)
    }

    /// ROC-030 — corrects a return of capital's date, total received, rate and note, checked
    /// again as a recording is, the rate giving its currency (ROC-010). Any other transaction
    /// is refused as not found. A refusal leaves the return of capital as it was.
    pub fn correct_return_of_capital(
        &mut self,
        tx_id: &str,
        asset_currency: &str,
        terms: ReturnOfCapitalTerms,
    ) -> Result<Transaction> {
        let existing = self
            .transactions
            .iter()
            .find(|t| t.id == tx_id && t.transaction_type == TransactionType::ReturnOfCapital)
            .ok_or(AccountError::TransactionNotFound)?;
        let received_currency = self.received_currency(terms.exchange_rate, asset_currency);
        let corrected =
            Transaction::return_of_capital_correcting(existing, received_currency, terms)?;
        self.splice_correction(tx_id, corrected).cloned()
    }

    /// TRX-062 / ROC-030 — the cash a return of capital of `terms` would credit, checked as
    /// recording it checks them; nothing is written.
    pub fn preview_return_of_capital(terms: ReturnOfCapitalTerms) -> StdResult<i64, AccountError> {
        let previewed =
            Transaction::return_of_capital(String::new(), String::new(), String::new(), terms)?;
        Ok(previewed.total_amount)
    }

    /// ROC-010 — the currency a total received at `exchange_rate` is in: the account's at a
    /// rate of exactly one, the asset's otherwise.
    fn received_currency(&self, exchange_rate: i64, asset_currency: &str) -> String {
        if exchange_rate == RATE_OF_ONE {
            self.currency.clone()
        } else {
            asset_currency.to_string()
        }
    }

    /// ROC-011 / ROC-031 — no return of capital of `asset_id` is dated before the account
    /// first held it.
    pub(super) fn ensure_returns_of_capital_follow_holding(
        &self,
        asset_id: &str,
    ) -> StdResult<(), AccountError> {
        let unheld = self.transactions.iter().any(|t| {
            t.asset_id == asset_id
                && t.transaction_type == TransactionType::ReturnOfCapital
                && !Self::held_on_or_before(&self.transactions, asset_id, t.date)
        });
        if unheld {
            Err(AccountError::ReturnOfCapitalBeforeHolding)
        } else {
            Ok(())
        }
    }

    /// ROC-025 / ROC-030 — the realized result of every sale, Fraction, write-off and return of
    /// capital of `asset_id` but `recorded`, as the replay's `pnl_map` gives it; each one that
    /// moved is queued as updated.
    fn follow_realized_results(
        &mut self,
        asset_id: &str,
        pnl_map: &HashMap<String, i64>,
        recorded: &str,
    ) {
        for tx in self.transactions.iter_mut().filter(|t| {
            t.asset_id == asset_id && t.id != recorded && t.transaction_type.realizes_at_its_place()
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

    /// ROC-050 — for every return of capital among an account's `transactions`, under its
    /// `method`, what the replay computes at its place, by transaction id. Nothing is refused.
    pub fn return_of_capital_figures_in(
        transactions: &[Transaction],
        method: CostBasisMethod,
    ) -> HashMap<String, ReturnOfCapitalFigures> {
        let assets: BTreeSet<&str> = transactions
            .iter()
            .filter(|t| t.transaction_type == TransactionType::ReturnOfCapital)
            .map(|t| t.asset_id.as_str())
            .collect();
        let mut figures = HashMap::new();
        for asset_id in assets {
            let pair: Vec<&Transaction> = transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let Ok(mut replayed) = Self::replay_pair(&pair, method, false) else {
                continue;
            };
            for (id, found) in replayed.paid_back {
                let lots = replayed.takes.remove(&id).unwrap_or_default();
                figures.insert(
                    id,
                    ReturnOfCapitalFigures {
                        quantity_held: non_cash_quantity_text(
                            found.quantity_held.clamp(0, i64::MAX as i128) as i64,
                        ),
                        cost_before: found.cost_before,
                        cost_lowered: found.cost_lowered,
                        lots: lots
                            .into_iter()
                            .map(|take| LoweredLot {
                                acquired_on: take.acquired_on,
                                cost_lowered: (take.cost / QUANTITY_UNIT) as i64,
                            })
                            .collect(),
                    },
                );
            }
        }
        figures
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

#[cfg(test)]
#[path = "return_of_capital_tests.rs"]
mod tests;
