//! The method an account's cost follows, the weighted average or first in, first out: the one
//! its country implies, the one stored, the one chosen (CBM-010 to CBM-031).

use super::super::wrapper::all_wrappers;
use super::*;

/// CBM-014 — the method a country implies, with the country it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ImpliedCostBasis {
    /// The method (CBM-011).
    pub method: CostBasisMethod,
    /// The country it comes from (ISO 3166-1 alpha-2): the wrapper's, else the account's,
    /// else the portfolio's.
    pub country: String,
}

/// CBM-011 / CBM-014 — the method an account of `country` (none: the portfolio's) in
/// `wrapper` starts with: its wrapper's country's when the wrapper belongs to a country's
/// list, otherwise its own country's; the weighted average where the country sets none.
pub fn implied_cost_basis(
    country: Option<&str>,
    wrapper: Option<&str>,
    portfolio_country: &str,
) -> ImpliedCostBasis {
    let wrapper_country = wrapper.and_then(|id| {
        all_wrappers()
            .iter()
            .find(|candidate| candidate.id == id)
            .and_then(|candidate| candidate.country)
    });
    let country = wrapper_country
        .or(country.filter(|country| !country.is_empty()))
        .unwrap_or(portfolio_country);
    ImpliedCostBasis {
        method: CostBasisMethod::implied_by(country),
        country: country.to_string(),
    }
}

impl Account {
    /// CBM-011 — the method the account's country implies: its wrapper's country when the
    /// wrapper belongs to a country's list, otherwise its own country, else the portfolio's.
    pub fn implied_cost_basis(&self, portfolio_country: &str) -> CostBasisMethod {
        implied_cost_basis(
            self.country.as_deref(),
            self.wrapper.as_deref(),
            portfolio_country,
        )
        .method
    }

    /// CBM-011 — a new account on the method its country implies.
    pub fn with_implied_cost_basis(mut self, portfolio_country: &str) -> Self {
        self.cost_basis_method = self.implied_cost_basis(portfolio_country);
        self
    }

    /// The account with the method storage holds (CBM-010).
    pub fn with_cost_basis_method(mut self, method: CostBasisMethod) -> Self {
        self.cost_basis_method = method;
        self
    }

    /// CBM-030 — the account on `method`: every holding replayed under it and every sale's
    /// and write-off's realized P&L refreshed; the transfers out are re-costed by
    /// `restate_transfers_out`, which the caller follows (TRF-025). The replay tolerates a
    /// ledger already inconsistent: the quantities do not move (CBM-026).
    /// The method it has already changes nothing (CBM-031).
    pub fn change_cost_basis_method(&mut self, method: CostBasisMethod) -> Result<()> {
        if self.cost_basis_method == method {
            return Ok(());
        }
        self.cost_basis_method = method;
        self.pending_changes
            .push(AccountChange::MethodChanged(method));
        for asset_id in self.non_cash_assets() {
            let pair_txs: Vec<&Transaction> = self
                .transactions
                .iter()
                .filter(|t| t.asset_id == asset_id)
                .collect();
            let (holding, pnl_map) =
                self.replay_holding(&asset_id, &pair_txs, Invariants::Tolerated)?;
            // No transfer is left out: every sale and write-off follows the new method.
            self.refresh_leaving(&asset_id, &pnl_map, "");
            self.pending_changes
                .push(AccountChange::HoldingUpserted(holding.clone()));
            self.upsert_holding_in_memory(holding);
        }
        Ok(())
    }
}
