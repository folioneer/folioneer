//! FEE-051 to FEE-054 — what the management fees took from each holding of an account.

use std::collections::HashMap;

use jiff::civil::Date;

use super::AccountDetailsUseCase;
use crate::context::account::{Account, AccountError, Transaction, TransactionType};
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::iso_text;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use crate::use_cases::shared::usable_rate::UsableRates;
use crate::use_cases::shared::valuation::convert_at_rate;

impl AccountDetailsUseCase {
    /// FEE-051/052/053 — cumulative management-fee value per `(account, asset)` and the
    /// account total, in account currency. Each `ManagementFee` transaction is valued at the
    /// carry-forward recorded price as of its own date (PRF-022); it contributes 0 when no
    /// price is recorded on or before that date (FEE-054) or no usable FX rate exists
    /// (FEE-073). When `as_of` is `Some`, only fees dated on or before it are counted (FEE-072).
    pub(super) async fn compute_management_fees(
        &self,
        all_txs: &[Transaction],
        account: &Account,
        rates: &UsableRates<'_>,
        as_of: Option<Date>,
    ) -> Result<(HashMap<String, i64>, i64), AccountError> {
        let mut by_asset: HashMap<String, i64> = HashMap::new();
        let mut total: i64 = 0;
        for t in all_txs {
            if t.transaction_type != TransactionType::ManagementFee {
                continue;
            }
            if let Some(as_of) = as_of {
                if t.date > as_of {
                    continue;
                }
            }
            let Some(asset) = self.asset_service.get_asset_by_id(&t.asset_id).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %t.asset_id, err = ?e, "compute_management_fees: get_asset_by_id failed");
                AccountError::DatabaseError
            })?
            else {
                continue;
            };
            let prices = self.asset_service.get_asset_prices(&t.asset_id).await.map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %t.asset_id, err = ?e, "compute_management_fees: get_asset_prices failed");
                AccountError::DatabaseError
            })?;
            let fee_date = iso_text(t.date);
            // PRF-022 carry-forward: latest recorded price dated ≤ the fee's date (prices are date-desc).
            let Some(price) = prices.iter().find(|p| p.date <= fee_date) else {
                continue; // FEE-054 — no recorded price → contributes 0
            };
            let value_asset_ccy = (t.quantity as i128 * price.price as i128 / QUANTITY_UNIT) as i64;
            // FEE-073 — converted to the account's currency as of the fee's date; no usable
            // rate → contributes 0.
            let fee_value = rates
                .rate_to_account(account, &asset.currency, t.date)
                .await?
                .map_or(0, |rate| convert_at_rate(value_asset_ccy, rate.rate_micros));
            let entry = by_asset.entry(t.asset_id.clone()).or_insert(0);
            *entry = entry.saturating_add(fee_value);
            total = total.saturating_add(fee_value);
        }
        Ok((by_asset, total))
    }
}
