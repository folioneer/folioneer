//! Shared fetch-scope builder (SPF-040) reused by `asset_price_fetch` and
//! `scheduled_fetch` so the MKT-116 (system cash) / MKT-151 (refresh-locked)
//! exclusions are defined once. An in-app fetch keeps apart the assets with no
//! symbol (`build_fetch_scope`, MKT-114); the scheduled run leaves them out
//! (`build_scope`).

use crate::context::account::{AccountError, AccountServiceContract};
use crate::context::asset::{
    derive_yahoo_symbol_with_exchange, Asset, AssetError, AssetServiceContract,
};
use crate::context::currency::CurrencyPair;
use crate::core::cash::is_cash_asset;
use crate::core::logger::BACKEND;
use std::collections::{HashMap, HashSet};

/// What an in-app fetch covers (MKT-110, MKT-114, MKT-116, MKT-151): the assets asked of the
/// provider, each with its symbol, and those with no symbol, skipped without asking it.
#[derive(Debug)]
pub struct FetchScope {
    /// The assets asked of the provider, each with its Yahoo symbol.
    pub asked: Vec<(Asset, String)>,
    /// MKT-114 — the assets whose symbol cannot be derived: skipped and listed unpriced
    /// (MKT-171), never asked of the provider.
    pub without_symbol: Vec<Asset>,
    /// `asset_id → currency` for every asset loaded (FXR-071).
    pub currency_by_asset: HashMap<String, String>,
}

impl FetchScope {
    /// MKT-111 — whether the fetch covers no asset at all.
    pub fn is_empty(&self) -> bool {
        self.asked.is_empty() && self.without_symbol.is_empty()
    }
}

/// Loads every asset in `asset_ids` once and returns the fetchable `scope`
/// (assets with a derivable Yahoo symbol and an unlocked price refresh, MKT-110,
/// MKT-151, ADR-014) alongside an `asset_id → currency` map covering all loaded
/// assets — including locked and non-derivable ones, which are excluded from
/// scope but still needed by FX-pair derivation (FXR-071). System cash assets
/// (MKT-116) never enter the map at all. An asset with no symbol is left out, as the
/// scheduled run leaves it (SPF-040).
pub async fn build_scope(
    asset_service: &dyn AssetServiceContract,
    asset_ids: HashSet<String>,
) -> Result<(Vec<(Asset, String)>, HashMap<String, String>), AssetError> {
    let scope = build_fetch_scope(asset_service, asset_ids).await?;
    Ok((scope.asked, scope.currency_by_asset))
}

/// MKT-110/114/116/151 — the scope of an in-app fetch: `build_scope`'s, with the assets that
/// have no symbol kept apart rather than left out.
pub async fn build_fetch_scope(
    asset_service: &dyn AssetServiceContract,
    asset_ids: HashSet<String>,
) -> Result<FetchScope, AssetError> {
    let mut asked: Vec<(Asset, String)> = Vec::new();
    let mut without_symbol: Vec<Asset> = Vec::new();
    let mut currency_by_asset: HashMap<String, String> = HashMap::new();
    for asset_id in asset_ids {
        if is_cash_asset(&asset_id) {
            continue;
        }
        let asset = match asset_service.get_asset_by_id(&asset_id).await {
            Ok(Some(asset)) => asset,
            Ok(None) => continue,
            Err(application_error) => {
                tracing::error!(
                    target: BACKEND,
                    asset_id = %asset_id,
                    err = ?application_error,
                    "fetch_scope: get_asset_by_id failed"
                );
                return Err(application_error);
            }
        };
        currency_by_asset.insert(asset_id, asset.currency.clone());
        // MKT-151 / ADR-014 — a locked asset is excluded from fetch scope,
        // preserving its most recently recorded price (same shape as the
        // system-cash exclusion above).
        if asset.price_refresh_blocked {
            continue;
        }
        match derive_yahoo_symbol_with_exchange(&asset.reference, asset.exchange.as_ref()) {
            Some(symbol) => asked.push((asset, symbol)),
            None => without_symbol.push(asset),
        }
    }
    Ok(FetchScope {
        asked,
        without_symbol,
        currency_by_asset,
    })
}

/// Derives the distinct foreign-currency `CurrencyPair`s (`asset_currency →
/// account_currency`) for the active holdings in `inputs` (FXR-071/013), reading
/// each asset's currency from the `currency_by_asset` map produced by
/// `build_scope`. Cash holdings and same-currency holdings are excluded; an asset
/// absent from the map (cash, not found) is skipped.
pub fn build_fx_pairs(
    inputs: Vec<(String, String)>,
    currency_by_asset: &HashMap<String, String>,
) -> Vec<CurrencyPair> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut pairs: Vec<CurrencyPair> = Vec::new();

    for (account_currency, asset_id) in inputs {
        if is_cash_asset(&asset_id) {
            continue;
        }
        let Some(asset_currency) = currency_by_asset.get(&asset_id) else {
            continue;
        };
        if *asset_currency == account_currency {
            continue;
        }
        if seen.insert((asset_currency.clone(), account_currency.clone())) {
            pairs.push(CurrencyPair::from_storage(
                asset_currency.clone(),
                account_currency,
            ));
        }
    }
    pairs
}

/// FXR-015 — the pair from each account's currency to the reference currency, for every
/// account whose currency differs from it, once each; pairs already in `pairs` are kept as
/// they are and not repeated.
pub fn with_reference_pairs<'a>(
    mut pairs: Vec<CurrencyPair>,
    account_currencies: impl IntoIterator<Item = &'a str>,
    reference_currency: &str,
) -> Vec<CurrencyPair> {
    let mut seen: HashSet<(String, String)> = pairs
        .iter()
        .map(|pair| (pair.from_currency.clone(), pair.to_currency.clone()))
        .collect();
    for currency in account_currencies {
        if currency != reference_currency
            && seen.insert((currency.to_string(), reference_currency.to_string()))
        {
            pairs.push(CurrencyPair::from_storage(
                currency.to_string(),
                reference_currency.to_string(),
            ));
        }
    }
    pairs
}

/// A lookup that failed while deriving the pairs of active foreign holdings.
#[derive(Debug, thiserror::Error)]
pub enum HoldingPairsError {
    /// Listing the accounts or their holdings failed.
    #[error(transparent)]
    Account(#[from] AccountError),
    /// Loading a held asset failed.
    #[error(transparent)]
    Asset(#[from] AssetError),
}

/// Derives the pair of every active (`quantity > 0`), non-cash foreign holding across
/// all accounts (FXR-071/013) — the pairs a rate refresh ensures before it fetches.
pub async fn holding_fx_pairs(
    account_service: &dyn AccountServiceContract,
    asset_service: &dyn AssetServiceContract,
    reference_currency: &str,
) -> Result<Vec<CurrencyPair>, HoldingPairsError> {
    // The caller's reach: every profile's (PFL-051C).
    let accounts = account_service.get_all().await?;
    let mut asset_ids: HashSet<String> = HashSet::new();
    let mut inputs: Vec<(String, String)> = Vec::new();
    let account_currencies: Vec<String> = accounts
        .iter()
        .map(|account| account.currency.clone())
        .collect();
    for account in accounts {
        let holdings = account_service
            .get_holdings_for_account(&account.id)
            .await?;
        for holding in holdings.into_iter().filter(|holding| holding.is_active()) {
            inputs.push((account.currency.clone(), holding.asset_id.clone()));
            asset_ids.insert(holding.asset_id);
        }
    }
    let (_, currency_by_asset) = build_scope(asset_service, asset_ids).await?;
    Ok(with_reference_pairs(
        build_fx_pairs(inputs, &currency_by_asset),
        account_currencies.iter().map(String::as_str),
        reference_currency,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::asset::{
        AssetCategory, AssetClass, MockAssetServiceContract, SYSTEM_CATEGORY_ID,
    };
    use crate::core::cash::system_cash_asset_id;

    fn make_category() -> AssetCategory {
        AssetCategory::from_storage(
            SYSTEM_CATEGORY_ID.to_string(),
            "generic.uncategorized".to_string(),
        )
    }

    fn make_asset(id: &str, reference: &str, locked: bool) -> Asset {
        Asset::restore(
            id.to_string(),
            crate::context::asset::AssetKind::Custom,
            "Test Asset".to_string(),
            AssetClass::Stocks,
            make_category(),
            "USD".to_string(),
            1,
            reference.to_string(),
            None,
            false,
            None,
            locked,
            false,
        )
    }

    // SPF-040 / MKT-116 — a system cash asset id is excluded before any asset lookup.
    #[tokio::test]
    async fn build_scope_excludes_system_cash_asset_without_lookup() {
        let cash_id = system_cash_asset_id("USD");
        let mut asset_service = MockAssetServiceContract::new();
        asset_service.expect_get_asset_by_id().times(0);

        let mut ids = HashSet::new();
        ids.insert(cash_id);
        let (scope, _) = build_scope(&asset_service, ids).await.unwrap();
        assert!(scope.is_empty(), "cash asset must never enter scope");
    }

    // SPF-040 / MKT-151 / ADR-014 — a refresh-locked asset is excluded from scope
    // but still appears in the currency map for FX-pair derivation.
    #[tokio::test]
    async fn build_scope_excludes_locked_asset_from_scope_but_keeps_currency_map() {
        let mut asset_service = MockAssetServiceContract::new();
        asset_service
            .expect_get_asset_by_id()
            .times(1)
            .returning(|_| Ok(Some(make_asset("locked-id", "AAPL", true))));

        let mut ids = HashSet::new();
        ids.insert("locked-id".to_string());
        let (scope, currency_by_asset) = build_scope(&asset_service, ids).await.unwrap();
        assert!(
            scope.is_empty(),
            "a locked asset must not enter fetch scope"
        );
        assert_eq!(
            currency_by_asset.get("locked-id").map(String::as_str),
            Some("USD"),
            "a locked asset must still appear in the currency map (FXR-071)"
        );
    }

    // SPF-040 / MKT-110 — an asset with no derivable Yahoo symbol is excluded from scope.
    #[tokio::test]
    async fn build_scope_excludes_asset_with_no_derivable_symbol() {
        let mut asset_service = MockAssetServiceContract::new();
        asset_service
            .expect_get_asset_by_id()
            .times(1)
            .returning(|_| Ok(Some(make_asset("no-ref-id", "", false))));

        let mut ids = HashSet::new();
        ids.insert("no-ref-id".to_string());
        let (scope, _) = build_scope(&asset_service, ids).await.unwrap();
        assert!(
            scope.is_empty(),
            "an asset with no derivable provider symbol must not enter scope"
        );
    }

    // SPF-040 — an eligible asset (unlocked, derivable symbol) enters the scope.
    #[tokio::test]
    async fn build_scope_includes_eligible_asset() {
        let mut asset_service = MockAssetServiceContract::new();
        asset_service
            .expect_get_asset_by_id()
            .times(1)
            .returning(|_| Ok(Some(make_asset("aapl-id", "AAPL", false))));

        let mut ids = HashSet::new();
        ids.insert("aapl-id".to_string());
        let (scope, currency_by_asset) = build_scope(&asset_service, ids).await.unwrap();
        assert_eq!(scope.len(), 1, "an eligible asset must enter scope");
        assert_eq!(scope[0].0.id, "aapl-id");
        assert_eq!(
            currency_by_asset.get("aapl-id").map(String::as_str),
            Some("USD")
        );
    }

    // SPF-040 — a repository failure surfaces as the typed AssetError::DatabaseError.
    #[tokio::test]
    async fn build_scope_surfaces_database_error_on_lookup_failure() {
        let mut asset_service = MockAssetServiceContract::new();
        asset_service
            .expect_get_asset_by_id()
            .times(1)
            .returning(|_| Err(AssetError::DatabaseError));

        let mut ids = HashSet::new();
        ids.insert("broken-id".to_string());
        let error = build_scope(&asset_service, ids).await.unwrap_err();
        assert!(matches!(error, AssetError::DatabaseError), "got: {error:?}");
    }

    fn pairs_as_tuples(pairs: &[CurrencyPair]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|pair| (pair.from_currency.clone(), pair.to_currency.clone()))
            .collect()
    }

    // FXR-015 — an account in another currency than the reference has its pair added once;
    // an account in the reference currency adds none; a pair already present is not repeated.
    #[test]
    fn fxr_015_each_account_currency_reaches_the_reference_currency() {
        let held = vec![CurrencyPair::from_storage("USD".into(), "CHF".into())];
        let pairs = with_reference_pairs(held, ["USD", "CHF", "GBP", "GBP"], "CHF");
        let keys: Vec<(String, String)> = pairs
            .into_iter()
            .map(|pair| (pair.from_currency, pair.to_currency))
            .collect();
        assert_eq!(
            keys,
            [
                ("USD".to_string(), "CHF".to_string()),
                ("GBP".to_string(), "CHF".to_string()),
            ]
        );
    }

    // FXR-071 — a foreign holding yields one (asset_currency → account_currency) pair.
    #[test]
    fn build_fx_pairs_creates_pair_for_foreign_holding() {
        let currency_by_asset = HashMap::from([("asset-usd".to_string(), "USD".to_string())]);
        let pairs = build_fx_pairs(
            vec![("EUR".to_string(), "asset-usd".to_string())],
            &currency_by_asset,
        );
        assert_eq!(
            pairs_as_tuples(&pairs),
            vec![("USD".to_string(), "EUR".to_string())]
        );
    }

    // FXR-013 — a holding whose currency equals the account currency yields no pair.
    #[test]
    fn build_fx_pairs_skips_same_currency_holding() {
        let currency_by_asset = HashMap::from([("asset-eur".to_string(), "EUR".to_string())]);
        let pairs = build_fx_pairs(
            vec![("EUR".to_string(), "asset-eur".to_string())],
            &currency_by_asset,
        );
        assert!(
            pairs.is_empty(),
            "same-currency holding must not yield a pair"
        );
    }

    // FXR-071 — a cash holding is filtered before the currency map is consulted.
    #[test]
    fn build_fx_pairs_skips_cash_holding() {
        let cash_id = system_cash_asset_id("USD");
        let pairs = build_fx_pairs(vec![("EUR".to_string(), cash_id)], &HashMap::new());
        assert!(pairs.is_empty(), "cash holding must not yield a pair");
    }

    // FXR-071 — a holding whose asset is absent from the map is skipped without error.
    #[test]
    fn build_fx_pairs_skips_missing_asset() {
        let pairs = build_fx_pairs(
            vec![("EUR".to_string(), "ghost".to_string())],
            &HashMap::new(),
        );
        assert!(pairs.is_empty(), "missing asset must not yield a pair");
    }

    // FXR-071 — two foreign holdings resolving to the same pair are de-duplicated.
    #[test]
    fn build_fx_pairs_dedups_repeated_pair() {
        let currency_by_asset = HashMap::from([
            ("asset-a".to_string(), "USD".to_string()),
            ("asset-b".to_string(), "USD".to_string()),
        ]);
        let pairs = build_fx_pairs(
            vec![
                ("EUR".to_string(), "asset-a".to_string()),
                ("EUR".to_string(), "asset-b".to_string()),
            ],
            &currency_by_asset,
        );
        assert_eq!(
            pairs_as_tuples(&pairs),
            vec![("USD".to_string(), "EUR".to_string())],
            "the same pair from two assets must appear once"
        );
    }
}
