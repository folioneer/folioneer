//! Price Movement baseline capture (PMV spec) — the **stateful** half of the
//! feature: the only piece that talks to a repository. Lives with its only
//! caller (`Dispatcher`), not in `use_cases::shared` — `shared/` is stateless
//! free functions (B18 forbids importing another use case; it does not
//! mandate `shared/`).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::NaiveDate;

use crate::context::account::{AccountService, Holding};
use crate::context::asset::{AssetClass, AssetPrice, AssetServiceContract};
use crate::context::currency::CurrencyService;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{from_chrono, iso_text};
use crate::use_cases::market_data::shared::price_movement::{
    PriceMovementBaseline, ReferenceRates,
};
use crate::use_cases::shared::global_value::{
    account_global_value, AssetValuationFacts, ValuationSnapshot,
};
use crate::use_cases::shared::usable_rate::UsableRates;

/// Captures the "before" snapshot at refresh start (PMV-020/021): every
/// account's holdings, the prices and rates they carry right now, and each
/// account's Global Value computed over that frozen snapshot.
pub struct PriceMovementCapture {
    account_service: Arc<AccountService>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
}

impl PriceMovementCapture {
    /// Creates a new capture instance.
    pub fn new(
        account_service: Arc<AccountService>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
        }
    }

    /// PMV-020/021/032/050 — builds the "before" snapshot for every account,
    /// over `scope_asset_ids` (the assets this fetch is about to attempt), as
    /// of `today`. Returns `None` on any lookup failure — including a holding
    /// referencing a missing asset — after logging via `tracing::warn!`
    /// (PMV-014: the fetch itself is never aborted or altered by reporting).
    /// This is where PMV-020's frozen rates are threaded: every rate the two
    /// readings will ever need is resolved once here, before the per-asset
    /// fetch loop, so a rate recorded meanwhile (FXR-075, FXR-110) can never
    /// leak into either reading.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub async fn capture(
        &self,
        scope_asset_ids: &HashSet<String>,
        today: NaiveDate,
    ) -> Option<PriceMovementBaseline> {
        let today_str = today.format("%Y-%m-%d").to_string();
        let reference_currency = match self.currency_service.reference_currency().await {
            Ok(reference_currency) => reference_currency,
            Err(error) => {
                tracing::warn!(target: BACKEND, err = ?error, "price_movement: reference currency not read; no report (PMV-014)");
                return None;
            }
        };
        let accounts = match self.account_service.accounts_in_use().await {
            Ok(accounts) => accounts,
            Err(error) => {
                tracing::warn!(target: BACKEND, err = ?error, "price_movement: account load failed; no report (PMV-014)");
                return None;
            }
        };

        let mut holdings_by_account: HashMap<String, Vec<Holding>> = HashMap::new();
        let mut assets: HashMap<String, AssetValuationFacts> = HashMap::new();
        let mut prices: HashMap<String, AssetPrice> = HashMap::new();
        let mut rates: HashMap<(String, String), i64> = HashMap::new();
        let mut reference_rates: HashMap<String, i64> = HashMap::new();
        let usable_rates = UsableRates::new(
            &self.account_service,
            self.asset_service.as_ref(),
            &self.currency_service,
        );
        let mut rate_missing_accounts: HashSet<String> = HashSet::new();
        let mut observed_from: Option<String> = None;

        for account in &accounts {
            let holdings = match self
                .account_service
                .get_holdings_for_account(&account.id)
                .await
            {
                Ok(holdings) => holdings,
                Err(error) => {
                    tracing::warn!(target: BACKEND, account_id = %account.id, err = ?error, "price_movement: holdings load failed; no report (PMV-014)");
                    return None;
                }
            };

            // PMV-040/042 — the account -> reference-currency leg, resolved here so
            // a rate recorded during the fetch loop (FXR-075, FXR-110) cannot move it.
            // Kept apart from the holdings' rates, which a purchase may give (FXR-039).
            if let Entry::Vacant(e) = reference_rates.entry(account.currency.clone()) {
                match self
                    .currency_service
                    .resolve_rate_micros(&account.currency, &reference_currency, &today_str)
                    .await
                {
                    Ok(Some(rate)) => {
                        e.insert(rate);
                    }
                    Ok(None) => {
                        rate_missing_accounts.insert(account.id.clone());
                    }
                    Err(error) => {
                        tracing::warn!(target: BACKEND, account_id = %account.id, err = ?error, "price_movement: reference rate lookup failed; no report (PMV-014)");
                        return None;
                    }
                }
            }

            for holding in holdings.iter().filter(|holding| holding.is_active()) {
                let asset = match self.asset_service.get_asset_by_id(&holding.asset_id).await {
                    Ok(Some(asset)) => asset,
                    // No test: an asset with a transaction is never deleted, so no portfolio
                    // brings this about.
                    Ok(None) => {
                        tracing::warn!(target: BACKEND, asset_id = %holding.asset_id, "price_movement: holding references missing asset; no report (PMV-014)");
                        return None;
                    }
                    Err(error) => {
                        tracing::warn!(target: BACKEND, asset_id = %holding.asset_id, err = ?error, "price_movement: asset load failed; no report (PMV-014)");
                        return None;
                    }
                };

                if asset.class != AssetClass::Cash {
                    // PMV-020 — the holding -> account-currency leg, frozen alongside it.
                    let holding_key = (asset.currency.clone(), account.currency.clone());
                    if let Entry::Vacant(e) = rates.entry(holding_key) {
                        match usable_rates
                            .rate_to_account(account, &asset.currency, from_chrono(today))
                            .await
                        {
                            Ok(Some(rate)) => {
                                e.insert(rate.rate_micros);
                            }
                            Ok(None) => {
                                rate_missing_accounts.insert(account.id.clone());
                            }
                            Err(error) => {
                                tracing::warn!(target: BACKEND, asset_id = %holding.asset_id, err = ?error, "price_movement: rate lookup failed; no report (PMV-014)");
                                return None;
                            }
                        }
                    }

                    let latest = match self.asset_service.get_latest_price(&holding.asset_id).await
                    {
                        Ok(latest) => latest,
                        Err(error) => {
                            tracing::warn!(target: BACKEND, asset_id = %holding.asset_id, err = ?error, "price_movement: price load failed; no report (PMV-014)");
                            return None;
                        }
                    };
                    if let Some(latest) = latest {
                        // PMV-050 — the earlier observation date spans the assets this
                        // fetch is about to attempt, not every holding.
                        if scope_asset_ids.contains(&holding.asset_id) {
                            observed_from = observed_from.max(Some(iso_text(latest.date)));
                        }
                        prices.insert(holding.asset_id.clone(), latest);
                    }
                }

                assets
                    .entry(holding.asset_id.clone())
                    .or_insert_with(|| AssetValuationFacts {
                        currency: asset.currency.clone(),
                        class: asset.class,
                    });
            }

            holdings_by_account.insert(account.id.clone(), holdings);
        }

        let snapshot = ValuationSnapshot {
            assets,
            prices,
            rates,
        };
        // PMV-021 — each account's Global Value over the frozen snapshot.
        let before_by_account = accounts
            .iter()
            .map(|account| {
                let holdings = holdings_by_account
                    .get(&account.id)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                (
                    account.id.clone(),
                    account_global_value(&account.currency, holdings, &snapshot),
                )
            })
            .collect();

        Some(PriceMovementBaseline {
            accounts,
            holdings_by_account,
            snapshot,
            before_by_account,
            observed_from,
            rate_missing_accounts,
            reference: ReferenceRates {
                currency: reference_currency,
                by_currency: reference_rates,
            },
        })
    }
}
