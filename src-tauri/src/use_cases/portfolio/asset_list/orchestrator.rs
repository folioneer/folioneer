use std::collections::HashMap;
use std::result::Result as StdResult;
use std::sync::Arc;

use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use crate::context::account::AccountService;
use crate::context::asset::{is_price_outdated, Asset, AssetError, AssetPrice, AssetService};
use crate::core::logger::BACKEND;
use crate::core::today::today;
use crate::shared::domain::name::order_of;
use crate::shared::domain::quantity::quantity_text;

/// AST-045 — what the list of assets tells of one, beside its own fields.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct AssetListLine {
    /// The asset.
    pub asset_id: String,
    /// Its last price, in its own currency (micro-units); none for a Cash Asset.
    pub last_price: Option<i64>,
    /// The observation date of its last price (`YYYY-MM-DD`).
    #[specta(type = Option<String>)]
    pub last_price_date: Option<Date>,
    /// MKT-205 — whether that price is outdated; `false` for an asset no account holds.
    pub price_outdated: bool,
    /// What the accounts of the profile in use hold of it, in all; none when none holds it.
    pub quantity: Option<String>,
    /// The accounts of the profile in use that hold it, by name.
    pub held_in: Vec<AssetHeldIn>,
}

/// AST-045 — what one account holds of an asset.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct AssetHeldIn {
    /// The account's name.
    pub account_name: String,
    /// The quantity it holds.
    pub quantity: String,
}

/// Reads the assets with their last price and the accounts that hold them.
pub struct AssetListUseCase {
    account_service: Arc<AccountService>,
    asset_service: Arc<AssetService>,
}

impl AssetListUseCase {
    /// Creates a new use case instance.
    pub fn new(account_service: Arc<AccountService>, asset_service: Arc<AssetService>) -> Self {
        Self {
            account_service,
            asset_service,
        }
    }

    /// AST-045 — every asset, archived or not, with its last price and the quantity the
    /// accounts of the profile in use hold; by name.
    pub async fn get_asset_list(&self) -> StdResult<Vec<AssetListLine>, AssetError> {
        let mut held = self.held_by_asset().await?;
        let mut prices = self.last_prices().await?;
        let mut assets = self.asset_service.get_all_assets_with_archived().await?;
        assets.sort_by_cached_key(|asset| (order_of(&asset.name), asset.id.clone()));
        let today = today();
        let line = |asset: &Asset| {
            let last = prices.remove(&asset.id).filter(|_| !asset.is_cash());
            let accounts = held.remove(&asset.id).unwrap_or_default();
            line_of(asset, last.as_ref(), &accounts, today)
        };
        Ok(assets.iter().map(line).collect())
    }

    /// The active holdings of the profile in use, by asset; each asset's by account name.
    async fn held_by_asset(&self) -> StdResult<HashMap<String, Vec<(String, i64)>>, AssetError> {
        let mut accounts = self.account_service.accounts_in_use().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_asset_list: accounts not read");
            AssetError::DatabaseError
        })?;
        accounts.sort_by_cached_key(|account| (order_of(&account.name), account.id.clone()));
        let mut held: HashMap<String, Vec<(String, i64)>> = HashMap::new();
        for account in accounts {
            let holdings = self
                .account_service
                .get_holdings_for_account(&account.id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, account_id = %account.id, err = ?e, "get_asset_list: holdings not read");
                    AssetError::DatabaseError
                })?;
            for holding in holdings.into_iter().filter(|holding| holding.is_active()) {
                held.entry(holding.asset_id)
                    .or_default()
                    .push((account.name.clone(), holding.quantity));
            }
        }
        Ok(held)
    }

    /// Every asset's last price, by asset.
    async fn last_prices(&self) -> StdResult<HashMap<String, AssetPrice>, AssetError> {
        let prices = self.asset_service.get_latest_prices().await.map_err(|e| {
            tracing::error!(target: BACKEND, err = ?e, "get_asset_list: last prices not read");
            AssetError::DatabaseError
        })?;
        Ok(prices
            .into_iter()
            .map(|price| (price.asset_id.clone(), price))
            .collect())
    }
}

/// AST-045 — one asset's line: `held` is each account's name and quantity.
fn line_of(
    asset: &Asset,
    last: Option<&AssetPrice>,
    held: &[(String, i64)],
    today: Date,
) -> AssetListLine {
    let total = held.iter().fold(0_i64, |total, (_, quantity)| {
        total.saturating_add(*quantity)
    });
    AssetListLine {
        asset_id: asset.id.clone(),
        last_price: last.map(|price| price.price),
        last_price_date: last.map(|price| price.date),
        price_outdated: !held.is_empty()
            && last.is_some_and(|price| {
                is_price_outdated(&asset.kind, &asset.class, price.date, today)
            }),
        quantity: (!held.is_empty()).then(|| quantity_text(&asset.id, total)),
        held_in: held
            .iter()
            .map(|(account_name, quantity)| AssetHeldIn {
                account_name: account_name.clone(),
                quantity: quantity_text(&asset.id, *quantity),
            })
            .collect(),
    }
}
