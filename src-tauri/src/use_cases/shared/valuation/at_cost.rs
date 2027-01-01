//! The holdings a value counts at their cost for want of a price (PRF-022A, PRF-028).

use super::*;
use crate::shared::domain::name::order_of;
use std::collections::BTreeMap;

/// PRF-028 — the assets, name by id, held as of `period_end` with no price recorded by then;
/// of them, the one asset read alone when there is an `asset_scope`.
pub(crate) fn held_at_cost(
    transactions: &[Transaction],
    priced_assets: &HashMap<String, PricedAsset>,
    asset_scope: Option<&str>,
    period_end: Date,
) -> BTreeMap<String, String> {
    priced_assets
        .iter()
        .filter(|(asset_id, priced)| {
            asset_scope.is_none_or(|scope| scope == asset_id.as_str())
                && priced.class != AssetClass::Cash
                && priced.price_as_of(period_end).is_none()
                && Account::quantity_held_as_of(transactions, asset_id, period_end) > 0
        })
        .map(|(asset_id, priced)| (asset_id.clone(), priced.name.clone()))
        .collect()
}

/// PRF-028 — the names of those assets, in the order of names, each once.
pub(crate) fn names_in_order(assets: BTreeMap<String, String>) -> Vec<String> {
    let mut names: Vec<String> = assets.into_values().collect();
    names.sort_by_cached_key(|name| order_of(name));
    names.dedup();
    names
}
