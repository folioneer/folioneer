//! ACC-027A to ACC-027F — the unrealized P&L of accounts in another currency, in the reference
//! currency: the rates read here, the costs followed by the account context.

use std::collections::HashMap;
use std::result::Result as StdResult;

use super::account_summaries::SummaryReader;
use crate::context::account::{reference_costs, Account, AccountError, ReferencePnl, Transaction};
use crate::context::currency::{latest_on_or_before, CurrencyRate};
use crate::core::logger::BACKEND;

/// ACC-023 — an account's unrealized P&L in its currency, with what it was computed on.
pub(super) struct UnrealizedPnl {
    /// Σ (value − cost), in account-currency micros.
    pub amount: i64,
    /// Σ the value of the holdings that carry one, in account-currency micros.
    pub value: i64,
    /// The assets of those holdings.
    pub asset_ids: Vec<String>,
}

impl SummaryReader {
    /// ACC-027A — by account, the unrealized P&L in the `reference` currency of those of `read`
    /// in another currency that carry one and can be converted: `rates` holds each currency's
    /// rate on the read date. `read` is a whole profile's: a transfer never leaves it (PFL-033).
    pub(super) async fn reference_pnls(
        &self,
        read: Vec<(Account, Vec<Transaction>)>,
        unrealized: &HashMap<String, UnrealizedPnl>,
        rates: &HashMap<String, Option<i64>>,
        reference: &str,
    ) -> StdResult<HashMap<String, ReferencePnl>, AccountError> {
        let converted: Vec<(String, i64)> = read
            .iter()
            .filter(|(account, _)| account.currency != reference)
            .filter(|(account, _)| unrealized.contains_key(&account.id))
            .filter_map(|(account, _)| {
                let rate = rates.get(&account.currency).copied().flatten()?;
                Some((account.id.clone(), rate))
            })
            .collect();
        if converted.is_empty() {
            return Ok(HashMap::new());
        }
        let history = self.rate_history(&read, reference).await?;
        let costs = reference_costs(&read, reference, |currency, date| {
            latest_on_or_before(history.get(currency)?, date)
        });
        let mut pnls = HashMap::new();
        for (account_id, rate) in converted {
            let Some(own) = unrealized.get(&account_id) else {
                continue;
            };
            let costs: Vec<_> = own
                .asset_ids
                .iter()
                .filter_map(|asset_id| costs.get(&(account_id.clone(), asset_id.clone())))
                .copied()
                .collect();
            let pnl = ReferencePnl::of(own.value, rate, &costs);
            pnls.insert(account_id, pnl);
        }
        Ok(pnls)
    }

    /// Every rate recorded from the currencies of `accounts` to `reference`, by currency, the
    /// latest first.
    async fn rate_history(
        &self,
        accounts: &[(Account, Vec<Transaction>)],
        reference: &str,
    ) -> StdResult<HashMap<String, Vec<CurrencyRate>>, AccountError> {
        let mut history = HashMap::new();
        for (account, _) in accounts {
            if account.currency == reference || history.contains_key(&account.currency) {
                continue;
            }
            let rates = self
                .currency_service
                .list_currency_rates(account.currency.clone(), reference.to_string())
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, currency = %account.currency, err = ?e, "portfolio total: rate history not read");
                    AccountError::DatabaseError
                })?;
            history.insert(account.currency.clone(), rates);
        }
        Ok(history)
    }
}
