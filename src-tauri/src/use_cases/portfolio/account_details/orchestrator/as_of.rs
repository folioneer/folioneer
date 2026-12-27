//! The account as it stood on a past date, rebuilt from its transactions.

use super::response::{assign_weights, current_value_of, holding_order};
use super::{
    realized_lost_of, AccountDetailsResponse, AccountDetailsUseCase, ClosedHoldingDetail,
    HoldingDetail, HoldingPeriodPerformance,
};
use crate::context::account::{Account, AccountError, TransactionType};
use crate::core::cash::{is_cash_asset, system_cash_asset_id};
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{from_chrono, iso_text, stored_date};
use crate::shared::domain::quantity::QUANTITY_UNIT;
use crate::use_cases::shared::valuation::convert_at_rate;
use jiff::civil::Date;
use std::collections::{HashMap, HashSet};
use std::result::Result as StdResult;

impl AccountDetailsUseCase {
    /// As-of view: reconstructs the account exactly as it stood on `as_of_date`
    /// from the transaction history (read-only). Mirrors the live view's DTO and
    /// arithmetic (i128 intermediates, Option-on-missing-price/FX), substituting
    /// per-asset replay for the stored Holding aggregates and carry-forward
    /// price/FX lookups for the live "latest" ones.
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub(super) async fn get_account_details_as_of(
        &self,
        account_id: &str,
        as_of_date: Date,
    ) -> StdResult<AccountDetailsResponse, AccountError> {
        if as_of_date > from_chrono(crate::core::today()) {
            return Err(AccountError::DateInFuture);
        }

        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;

        let all_txs = self
            .account_service
            .get_all_transactions_for_account(account_id)
            .await?;

        // DIV-070/073 — dividends credited on or before the as-of date, per asset
        // and in total. Dividends are stored in account currency.
        let mut dividends_by_asset: HashMap<String, i64> = HashMap::new();
        let mut total_dividends_received: i64 = 0;
        // ACD-053 — net cash input as of the date: deposits − withdrawals dated ≤ as_of.
        let mut total_net_cash_input: i64 = 0;
        let mut positions_brought_in: i64 = 0;
        for t in &all_txs {
            if t.date > as_of_date {
                continue;
            }
            match t.transaction_type {
                TransactionType::Dividend => {
                    let entry = dividends_by_asset.entry(t.asset_id.clone()).or_insert(0);
                    *entry = entry.saturating_add(t.total_amount);
                    total_dividends_received =
                        total_dividends_received.saturating_add(t.total_amount);
                }
                TransactionType::Deposit => {
                    total_net_cash_input = total_net_cash_input.saturating_add(t.total_amount);
                }
                TransactionType::Withdrawal => {
                    total_net_cash_input = total_net_cash_input.saturating_sub(t.total_amount);
                }
                // ACD-058 — an opening balance and a transfer in bring their positions in at
                // their cost; a transfer out takes its cost out (TRF-026).
                TransactionType::OpeningBalance | TransactionType::TransferIn => {
                    positions_brought_in = positions_brought_in.saturating_add(t.total_amount);
                }
                TransactionType::TransferOut => {
                    positions_brought_in = positions_brought_in.saturating_sub(t.total_amount);
                }
                _ => {}
            }
        }

        // FEE-052/053/072 — cumulative management fees per asset + total, fees dated ≤ as_of.
        let rates = self.usable_rates();
        let (management_fees_by_asset, total_management_fees) = self
            .compute_management_fees(&all_txs, &account, &rates, Some(as_of_date))
            .await?;

        let as_of_text = iso_text(as_of_date);
        let mut details: Vec<HoldingDetail> = Vec::new();
        let mut closed_details: Vec<ClosedHoldingDetail> = Vec::new();
        let mut total_global_value: i64 = 0;
        let mut total_cost_basis: i64 = 0;
        let mut total_realized_pnl: i64 = 0;

        // Distinct non-cash assets with at least one transaction on or before the
        // as-of date. Each reconstructs to an active (qty > 0), closed (qty 0 with
        // a sell), or absent holding on the date.
        let mut seen: HashSet<&str> = HashSet::new();
        for transaction in &all_txs {
            let asset_id = transaction.asset_id.as_str();
            if is_cash_asset(asset_id) || transaction.date > as_of_date {
                continue;
            }
            if !seen.insert(asset_id) {
                continue;
            }

            let reconstruction = Account::reconstruct_holding_as_of(
                &all_txs,
                asset_id,
                as_of_date,
                account.cost_basis_method,
            );
            let realized_pnl = reconstruction.total_realized_pnl;
            total_realized_pnl = total_realized_pnl.saturating_add(realized_pnl);

            let asset = self
                .asset_service
                .get_asset_by_id(asset_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_account_details_as_of: get_asset_by_id failed");
                    AccountError::DatabaseError
                })?
                .ok_or_else(|| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, "get_account_details_as_of: transaction references missing asset");
                    AccountError::DatabaseError
                })?;

            // Closed-as-of: qty 0 on the date with a recorded sell → closed row.
            if reconstruction.quantity <= 0 {
                if let Some(last_sold_date) = reconstruction.last_sold_date {
                    let dividends_received = *dividends_by_asset.get(asset_id).unwrap_or(&0);
                    closed_details.push(ClosedHoldingDetail {
                        asset_id: asset_id.to_string(),
                        asset_name: asset.name,
                        asset_reference: asset.reference,
                        realized_pnl,
                        dividends_received,
                        last_sold_date,
                    });
                }
                continue;
            }

            // Active-as-of: enrich with the carry-forward price + FX as of the date.
            let cost_basis = (reconstruction.quantity as i128
                * reconstruction.average_price as i128
                / QUANTITY_UNIT) as i64;
            total_cost_basis = total_cost_basis.saturating_add(cost_basis);

            // FXR-035 — resolve the rate to value this holding in the account
            // currency as of the date. Identity pair → 1.0 without a lookup.
            let resolved_rate = rates
                .rate_to_account(&account, &asset.currency, as_of_date)
                .await?;
            let conversion_rate: Option<i64> =
                resolved_rate.as_ref().map(|resolved| resolved.rate_micros);
            let fx_rate_date: Option<Date> = resolved_rate
                .and_then(|resolved| resolved.rate_date)
                .and_then(|date| stored_date(&date));

            // Carry-forward price: latest recorded price dated on or before the
            // as-of date (asset native currency). get_asset_prices is date DESC,
            // so the first match is the most recent on or before the date.
            let prices = self
                .asset_service
                .get_asset_prices(asset_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_account_details_as_of: get_asset_prices failed");
                    AccountError::DatabaseError
                })?;
            let price_as_of = prices.iter().find(|p| p.date <= as_of_text);

            // FXR-030 — carry-forward price converted to account currency, i128
            // intermediates (ACD-024); same-currency resolves to 1.0. None when no
            // price exists on or before the date or no usable rate (FXR-034).
            let converted_price: Option<i64> = match (price_as_of, conversion_rate) {
                (Some(price), Some(rate)) => Some(convert_at_rate(price.price, rate)),
                _ => None,
            };

            let (
                current_price,
                current_price_date,
                current_price_source,
                unrealized_pnl,
                performance_pct,
            ) = if let Some(price) = price_as_of {
                // FXR-030/031/032 — P&L from the converted price; None without a rate.
                let (unrealized_pnl, performance_pct) = match converted_price {
                    Some(converted) => {
                        let unrealized_pnl = ((converted as i128
                            - reconstruction.average_price as i128)
                            * reconstruction.quantity as i128
                            / QUANTITY_UNIT) as i64;
                        let performance_pct = if cost_basis != 0 {
                            Some((unrealized_pnl as i128 * 100_000_000 / cost_basis as i128) as i64)
                        } else {
                            None
                        };
                        (Some(unrealized_pnl), performance_pct)
                    }
                    None => (None, None),
                };
                (
                    Some(price.price),
                    stored_date(&price.date),
                    Some(price.source.clone()),
                    unrealized_pnl,
                    performance_pct,
                )
            } else {
                (None, None, None, None, None)
            };

            // CSH-094 / FXR-041 / ACD-052 — market value in account currency as of
            // the date, which the holding contributes to the Global Value.
            // PRF-022A / FXR-034 — with no recorded price or no usable rate as of the date,
            // its cost.
            let at_cost_in_asset_currency =
                (asset.currency == account.currency).then_some(cost_basis);
            let market_value = converted_price.map_or(cost_basis, |converted| {
                (reconstruction.quantity as i128 * converted as i128 / QUANTITY_UNIT) as i64
            });
            total_global_value = total_global_value.saturating_add(market_value);

            let dividends_received = *dividends_by_asset.get(asset_id).unwrap_or(&0);
            let total_return_pct: Option<i64> = match unrealized_pnl {
                Some(upnl) if cost_basis != 0 => Some(
                    ((upnl as i128 + dividends_received as i128) * 100_000_000 / cost_basis as i128)
                        as i64,
                ),
                _ => None,
            };

            details.push(HoldingDetail {
                asset_id: asset_id.to_string(),
                asset_name: asset.name,
                asset_reference: asset.reference,
                quantity: crate::shared::domain::quantity::non_cash_quantity_text(
                    reconstruction.quantity,
                ),
                average_price: reconstruction.average_price,
                cost_basis,
                realized_pnl,
                realized_lost: realized_lost_of(&all_txs, asset_id, Some(as_of_date)), // WOF-022
                asset_currency: asset.currency,
                current_price,
                current_price_date,
                current_price_source,
                price_outdated: false, // MKT-206 — none in the past-date view
                unrecorded_splits: Vec::new(), // MKT-231 — none in the past-date view
                marked_splits: Vec::new(), // MKT-235 — none in the past-date view
                unrealized_pnl,
                performance_pct,
                dividends_received,
                total_return_pct,
                fx_rate_date,
                management_fees: *management_fees_by_asset.get(asset_id).unwrap_or(&0), // FEE-052
                market_value,                                                           // ACD-052
                // MKT-143, or its cost with no recorded price (PRF-022A)
                current_value: current_value_of(reconstruction.quantity, current_price)
                    .or(at_cost_in_asset_currency),
                weight_pct: None, // ACD-052 — set once the Global Value is known
                fee_rate_percent_micros: None, // FEE-074 — as-of view carries no schedule info
                // ACD-054 — windowed returns are live-view only; the as-of view carries all-None.
                period_performance: HoldingPeriodPerformance::default(),
                // HNO-040 — notes are a live-view affordance; the as-of view omits them.
                note_text: None,
                note_threshold_price: None,
                note_threshold_direction: None,
                note_alarm_triggered: false,
            });
        }

        // CSH-090/094 — include the system Cash Holding with its balance on the date, at any
        // balance, as the live view does. Cash carries no cost basis and no price; its quantity
        // counts as account-currency value directly.
        let cash_balance = Account::cash_balance_as_of(&all_txs, as_of_date);
        let cash_asset_id = system_cash_asset_id(&account.currency);
        let cash_asset = self
            .asset_service
            .get_asset_by_id(&cash_asset_id)
            .await
            .map_err(|e| {
                tracing::error!(target: BACKEND, asset_id = %cash_asset_id, err = ?e, "get_account_details_as_of: get cash asset failed");
                AccountError::DatabaseError
            })?;
        // CSH-094 — with no Cash Asset (CSH-012 seeds it with the account) nothing is in cash:
        // no line. A balance with no Cash Asset is an inconsistent store.
        if cash_asset.is_none() && cash_balance != 0 {
            tracing::error!(target: BACKEND, asset_id = %cash_asset_id, "get_account_details_as_of: cash asset missing");
            return Err(AccountError::DatabaseError);
        }
        if let Some(cash_asset) = cash_asset {
            total_global_value = total_global_value.saturating_add(cash_balance);
            details.push(HoldingDetail {
                quantity: crate::shared::domain::quantity::quantity_text(
                    &cash_asset_id,
                    cash_balance,
                ),
                asset_id: cash_asset_id,
                asset_name: cash_asset.name,
                asset_reference: cash_asset.reference,
                average_price: 1_000_000,
                cost_basis: 0,
                realized_pnl: 0,
                realized_lost: 0,
                asset_currency: account.currency.clone(),
                current_price: None,
                current_price_date: None,
                current_price_source: None,
                price_outdated: false, // MKT-206 — none in the past-date view
                unrecorded_splits: Vec::new(), // MKT-231 — none in the past-date view
                marked_splits: Vec::new(), // MKT-235 — none in the past-date view
                unrealized_pnl: None,
                performance_pct: None,
                dividends_received: 0,
                total_return_pct: None,
                fx_rate_date: None,
                management_fees: 0, // cash holdings never have management fees
                market_value: cash_balance, // ACD-052 — cash value is its balance
                current_value: None, // MKT-143 — cash carries no price
                weight_pct: None,   // ACD-052 — set once the Global Value is known
                fee_rate_percent_micros: None, // FEE-074
                period_performance: HoldingPeriodPerformance::default(), // ACD-054
                note_text: None,    // HNO-040 — no notes in the as-of view
                note_threshold_price: None,
                note_threshold_direction: None,
                note_alarm_triggered: false,
            });
        }

        // ACD-033/046 — the core's stable order (ADR-027).
        details
            .sort_by(|a, b| holding_order(&a.asset_name, &a.asset_id, &b.asset_name, &b.asset_id));
        closed_details
            .sort_by(|a, b| holding_order(&a.asset_name, &a.asset_id, &b.asset_name, &b.asset_id));

        // MKT-040 — sum unrealized_pnl across qualifying holdings; None when none.
        let qualifying_pnls: Vec<i64> = details.iter().filter_map(|d| d.unrealized_pnl).collect();
        let total_unrealized_pnl = if qualifying_pnls.is_empty() {
            None
        } else {
            Some(qualifying_pnls.iter().sum())
        };

        let total_holding_count = (details.len() + closed_details.len()) as i64;

        assign_weights(&mut details, total_global_value);

        Ok(AccountDetailsResponse {
            account_name: account.name,
            holdings: details,
            closed_holdings: closed_details,
            total_holding_count,
            total_cost_basis,
            total_realized_pnl,
            total_unrealized_pnl,
            total_global_value,
            total_dividends_received,
            total_management_fees, // FEE-053/072
            total_net_cash_input,  // ACD-053
            total_capital_brought_in: total_net_cash_input.saturating_add(positions_brought_in), // ACD-058
            outdated_price_count: 0, // MKT-206
            created_by: self.creator_of(account_id).await?,
        })
    }
}
