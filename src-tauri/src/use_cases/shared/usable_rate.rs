//! The rate that converts what an account holds: the one recorded, else the one a purchase
//! gives (FXR-035, FXR-038).

use std::collections::HashMap;
use std::result::Result as StdResult;
use std::sync::Arc;

use jiff::civil::Date;
use tokio::sync::Mutex;

use crate::context::account::{Account, AccountError, AccountService, Transaction};
use crate::context::asset::AssetServiceContract;
use crate::context::currency::{CurrencyService, ResolvedRate};
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::iso_text;

/// A purchase between two currencies that gives a rate.
struct PurchaseRate {
    from_currency: String,
    to_currency: String,
    rate_micros: i64,
    purchase: Transaction,
}

/// The usable rates of one reading. A profile's purchases are read once, and only when a
/// pair has no recorded rate.
pub(crate) struct UsableRates<'a> {
    account_service: &'a AccountService,
    asset_service: &'a dyn AssetServiceContract,
    currency_service: &'a CurrencyService,
    purchases_by_profile: Mutex<HashMap<String, Arc<Vec<PurchaseRate>>>>,
}

impl<'a> UsableRates<'a> {
    pub(crate) fn new(
        account_service: &'a AccountService,
        asset_service: &'a dyn AssetServiceContract,
        currency_service: &'a CurrencyService,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
            purchases_by_profile: Mutex::new(HashMap::new()),
        }
    }

    /// FXR-035 / FXR-038 — the rate from `from_currency` to the account's currency as of
    /// `as_of`, with its date: the latest recorded one, else that of the latest
    /// purchase in the pair in the account's profile. None when there is neither (FXR-034).
    pub(crate) async fn rate_to_account(
        &self,
        account: &Account,
        from_currency: &str,
        as_of: Date,
    ) -> StdResult<Option<ResolvedRate>, AccountError> {
        let recorded = self
            .currency_service
            .resolve_rate(from_currency, &account.currency, &iso_text(as_of))
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, from = %from_currency, to = %account.currency, as_of = %as_of, err = ?e, "usable rate: resolve_rate failed");
                AccountError::DatabaseError
            })?;
        if recorded.is_some() {
            return Ok(recorded);
        }
        let purchases = self.purchases_of(&account.profile_id).await?;
        Ok(purchases
            .iter()
            .filter(|given| {
                given.from_currency == from_currency
                    && given.to_currency == account.currency
                    && given.purchase.date <= as_of
            })
            .max_by(|a, b| a.purchase.replay_order(&b.purchase))
            .map(|given| ResolvedRate {
                rate_micros: given.rate_micros,
                rate_date: Some(iso_text(given.purchase.date)),
            }))
    }

    /// The purchases of the profile's accounts that give a rate (FXR-043).
    async fn purchases_of(
        &self,
        profile_id: &str,
    ) -> StdResult<Arc<Vec<PurchaseRate>>, AccountError> {
        let known = self
            .purchases_by_profile
            .lock()
            .await
            .get(profile_id)
            .cloned();
        if let Some(purchases) = known {
            return Ok(purchases);
        }
        let mut currencies: HashMap<String, String> = HashMap::new();
        let mut purchases = Vec::new();
        for account in self.account_service.accounts_in_profile(profile_id).await? {
            let transactions = self
                .account_service
                .get_all_transactions_for_account(&account.id)
                .await?;
            for transaction in transactions {
                let Some(rate_micros) = transaction.purchase_rate() else {
                    continue;
                };
                let from_currency = match currencies.get(&transaction.asset_id) {
                    Some(currency) => currency.clone(),
                    None => {
                        let currency = self.currency_of(&transaction.asset_id).await?;
                        currencies.insert(transaction.asset_id.clone(), currency.clone());
                        currency
                    }
                };
                purchases.push(PurchaseRate {
                    from_currency,
                    to_currency: account.currency.clone(),
                    rate_micros,
                    purchase: transaction,
                });
            }
        }
        let purchases = Arc::new(purchases);
        let mut by_profile = self.purchases_by_profile.lock().await;
        by_profile.insert(profile_id.to_string(), Arc::clone(&purchases));
        Ok(purchases)
    }

    async fn currency_of(&self, asset_id: &str) -> StdResult<String, AccountError> {
        self.asset_service
            .get_asset_by_id(asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "usable rate: get_asset_by_id failed");
                AccountError::DatabaseError
            })?
            .map(|asset| asset.currency)
            .ok_or_else(|| {
                tracing::error!(target: BACKEND, asset_id = %asset_id, "usable rate: a purchase references a missing asset");
                AccountError::DatabaseError
            })
    }
}
