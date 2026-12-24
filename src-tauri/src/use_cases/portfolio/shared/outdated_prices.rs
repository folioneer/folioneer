//! MKT-209 — the holdings whose price is outdated, read with the account summaries: what the
//! counts of MKT-206 count.

use std::collections::HashMap;

use chrono::NaiveDate;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

use super::account_summaries::SummaryReader;
use crate::context::account::{Account, AccountError};
use crate::context::asset::is_price_outdated;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{stored_date, to_chrono};
use crate::shared::domain::quantity::worth;
use crate::use_cases::shared::valuation::convert_at_rate;

/// MKT-209 — one active holding whose price is outdated (MKT-205).
#[derive(Debug, Serialize, Clone, PartialEq, Eq, Type)]
pub struct OutdatedHoldingPrice {
    /// The account that holds the asset.
    pub account_id: String,
    /// The account's name.
    pub account_name: String,
    /// The asset held.
    pub asset_id: String,
    /// The asset's name.
    pub asset_name: String,
    /// The account's currency, `value`'s.
    pub currency: String,
    /// The holding's value in the account's currency (micro-units); none when no usable rate
    /// converts it (FXR-034).
    pub value: Option<i64>,
    /// The observation date of the asset's latest price (`YYYY-MM-DD`).
    #[specta(type = String)]
    pub price_date: Date,
}

/// MKT-209 — the oldest price first, then by account name and asset name, case ignored.
pub(super) fn oldest_first(prices: &mut [OutdatedHoldingPrice]) {
    prices.sort_by_cached_key(|price| {
        (
            price.price_date,
            price.account_name.to_lowercase(),
            price.asset_name.to_lowercase(),
            price.account_id.clone(),
            price.asset_id.clone(),
        )
    });
}

impl SummaryReader {
    /// MKT-206 / MKT-209 — the account's active holdings whose price is outdated (MKT-205),
    /// each judged on its latest price's observation date. A price that cannot be read is not
    /// among them, as it is left out of the value (MKT-031).
    pub(super) async fn outdated_prices(
        &self,
        account: &Account,
        today: NaiveDate,
    ) -> Result<Vec<OutdatedHoldingPrice>, AccountError> {
        let holdings = self
            .account_service
            .get_holdings_for_account(&account.id)
            .await?;
        let as_of = today.format("%Y-%m-%d").to_string();
        let mut rates: HashMap<String, Option<i64>> = HashMap::new();
        let mut outdated = Vec::new();
        for holding in holdings.iter().filter(|holding| holding.is_active()) {
            let Some(asset) = self
                .asset_service
                .get_asset_by_id(&holding.asset_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_summaries: get_asset_by_id failed (outdated prices)");
                    AccountError::DatabaseError
                })?
            else {
                continue;
            };
            let latest = match self.asset_service.get_latest_price(&holding.asset_id).await {
                Ok(Some(latest)) => latest,
                Ok(None) => continue,
                Err(e) => {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_summaries: get_latest_price failed; holding left out of the outdated prices (MKT-031)");
                    continue;
                }
            };
            let Some(price_date) = stored_date(&latest.date).filter(|date| {
                is_price_outdated(&asset.kind, &asset.class, to_chrono(*date), today)
            }) else {
                continue;
            };
            let rate = match rates.get(&asset.currency) {
                Some(rate) => *rate,
                None => {
                    let rate = self
                .currency_service
                .resolve_rate_micros(&asset.currency, &account.currency, &as_of)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_summaries: resolve_rate_micros failed (outdated prices)");
                    AccountError::DatabaseError
                })?;
                    rates.insert(asset.currency.clone(), rate);
                    rate
                }
            };
            outdated.push(OutdatedHoldingPrice {
                account_id: account.id.clone(),
                account_name: account.name.clone(),
                asset_id: asset.id,
                asset_name: asset.name,
                currency: account.currency.clone(),
                // PMV-023 — the price converted first, then the quantity: the account's value.
                value: rate
                    .map(|rate| worth(holding.quantity, convert_at_rate(latest.price, rate))),
                price_date,
            });
        }
        Ok(outdated)
    }
}
