//! The account as it stands today, read from its stored holdings (ACD-012 to ACD-050).

use super::super::unrecorded_split::unrecorded_splits;
use super::period_performance::{compute_period_performance, PeriodPerformanceInputs};
use super::response::{assign_weights, current_value_of, holding_order};
use super::{
    realized_lost_of, split_mark, AccountDetailsResponse, AccountDetailsUseCase,
    ClosedHoldingDetail, HoldingDetail, HoldingPeriodPerformance,
};
use crate::context::account::{AccountError, PeriodWindowStarts, TransactionType};
use crate::context::asset::is_price_outdated;
use crate::core::logger::BACKEND;
use crate::shared::domain::iso_date::{from_chrono, stored_date, to_chrono};
use crate::shared::domain::quantity::QUANTITY_UNIT;
use crate::use_cases::shared::valuation::{
    convert_at_rate, load_priced_assets, load_rate_map_for_dates, market_valued_flow_dates,
};
use chrono::NaiveDate;
use jiff::civil::Date;
use std::collections::{BTreeSet, HashMap};
use std::result::Result as StdResult;

impl AccountDetailsUseCase {
    /// Live view: holdings as they stand today, read from the stored Holding
    /// aggregates (ACD-012 to ACD-050).
    #[expect(clippy::too_many_lines, reason = "not cut yet")]
    pub(super) async fn get_account_details_live(
        &self,
        account_id: &str,
    ) -> StdResult<AccountDetailsResponse, AccountError> {
        // ACD-032 — fetch account; bail with not-found if missing (ACD-012)
        let account = self
            .account_service
            .get_by_id(account_id)
            .await?
            .ok_or_else(|| AccountError::AccountNotFound {
                account_id: account_id.to_string(),
            })?;

        // ACD-034 — total count before quantity filter
        let all_holdings = self
            .account_service
            .get_holdings_for_account(account_id)
            .await?;
        let total_holding_count = all_holdings.len() as i64;

        // ACD-047 — total realized pnl from ALL holdings (active + closed)
        let total_realized_pnl: i64 = all_holdings.iter().map(|h| h.total_realized_pnl).sum();

        // ACD-020 — active holdings (quantity > 0); ACD-044 — closed (quantity == 0, last_sold_date set).
        // CSH-090 — the Cash Holding is always active, even at quantity 0 (never closed), so the
        // cash row is always shown. The predicate runs on raw holdings before asset-class
        // enrichment, so it tests the deterministic cash-asset id prefix, not the class.
        let (active_holdings, closed_holdings_raw): (Vec<_>, Vec<_>) = all_holdings
            .into_iter()
            .partition(|h| h.is_active() || crate::core::cash::is_cash_asset(&h.asset_id));

        // ACD-022 — enrich each active holding with asset metadata; ACD-021 — archived assets included
        // CSH-094 — accumulate the Global Value as we go: cash quantity + Σ priced non-cash holdings.
        // CSH-093 — accumulate the total cost basis from non-cash holdings only (cash has no
        // cost basis by spec; its `cost_basis` field is set to 0 below so the row stays blank).
        // DIV-070/073 — sum Dividend cash per (account, asset) and across the whole account,
        // from a single transaction fetch. Dividends are stored in account currency.
        let all_txs = self
            .account_service
            .get_all_transactions_for_account(account_id)
            .await?;
        let mut dividends_by_asset: HashMap<String, i64> = HashMap::new();
        let mut total_dividends_received: i64 = 0;
        // ACD-053 — net external cash input since inception: deposits − withdrawals.
        let mut total_net_cash_input: i64 = 0;
        let mut positions_brought_in: i64 = 0;
        for t in &all_txs {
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

        // FEE-052/053 — cumulative management fees per asset + account total (all fees to date).
        let rates = self.usable_rates();
        let (management_fees_by_asset, total_management_fees) = self
            .compute_management_fees(&all_txs, &account, &rates, None)
            .await?;

        // FEE-074 — annual rate of the active fee schedule per asset for this account.
        let fee_rate_by_asset = self.fee_rates_of(account_id).await?;

        // MKT-235 — the account's split marks (live view only).
        let split_marks = self.marks_of(account_id).await?;

        // HNO-040 — holding notes per asset for this account (live view only).
        let note_by_asset = self.notes_of(account_id).await?;

        // FXR-035 — valuation date for resolving FX rates is "today"; the
        // write-guard (FXR-022) forbids future-dated rates, so the latest rate
        // on or before today is simply the latest recorded rate.
        let today_date = crate::core::today();

        // ACD-054/055 — the windowed position returns value each holding at the
        // five window-start dates, so historical prices and FX rates for those
        // dates are preloaded once for all holdings.
        let window_starts = PeriodWindowStarts::ending_at(from_chrono(today_date));
        let priced_assets = load_priced_assets(self.asset_service.as_ref(), &all_txs).await?;
        // PRF-086 — opening balances are valued at their entry date inside the
        // window flows, so those dates join the pre-resolved set.
        let mut window_rate_dates: BTreeSet<NaiveDate> =
            window_starts.valuation_dates().map(to_chrono).into();
        window_rate_dates.extend(market_valued_flow_dates(&all_txs));
        let window_rate_dates: Vec<NaiveDate> = window_rate_dates.into_iter().collect();
        let window_rate_map =
            load_rate_map_for_dates(&rates, &account, &priced_assets, &window_rate_dates).await?;
        let period_performance_inputs = PeriodPerformanceInputs {
            all_transactions: &all_txs,
            priced_assets: &priced_assets,
            rate_map: &window_rate_map,
            account_currency: &account.currency,
            window_starts,
            today: today_date,
        };

        let mut details: Vec<HoldingDetail> = Vec::with_capacity(active_holdings.len());
        let mut total_global_value: i64 = 0;
        let mut total_cost_basis: i64 = 0;
        for holding in active_holdings {
            let asset = self
                .asset_service
                .get_asset_by_id(&holding.asset_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_details: get_asset_by_id failed");
                    AccountError::DatabaseError
                })?
                .ok_or_else(|| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, "get_account_details: holding references missing asset");
                    AccountError::DatabaseError
                })?;

            let is_cash = asset.class == crate::context::asset::AssetClass::Cash;

            // CSH-093 — cash holdings carry no cost basis. Non-cash uses the standard
            // (quantity × average_price) formula with i128 intermediates (ACD-023/024).
            let cost_basis = if is_cash {
                0
            } else {
                let computed = (holding.quantity as i128 * holding.average_price as i128
                    / QUANTITY_UNIT) as i64;
                total_cost_basis = total_cost_basis.saturating_add(computed);
                computed
            };

            // FXR-030/035 — resolve the rate to value this non-cash holding in the
            // account currency. An identity pair resolves to 1.0 without a lookup
            // (same-currency unchanged, MKT-033); a foreign pair with no usable rate
            // yields None and the holding falls back to the FXR-034 mismatch path.
            let resolved_rate = if is_cash {
                None
            } else {
                rates
                    .rate_to_account(&account, &asset.currency, from_chrono(today_date))
                    .await?
            };
            let conversion_rate: Option<i64> =
                resolved_rate.as_ref().map(|resolved| resolved.rate_micros);
            // FXR-090 — date of the FX rate used; None for identity (same-currency)
            // and no-rate holdings, so the staleness label shows only on a
            // converted foreign value.
            let fx_rate_date: Option<Date> = resolved_rate
                .and_then(|resolved| resolved.rate_date)
                .and_then(|date| stored_date(&date));

            // MKT-031 — fetch latest price, degrade gracefully on failure
            let latest_price = self
                .asset_service
                .get_latest_price(&holding.asset_id)
                .await
                .ok()
                .flatten();

            // FXR-030 — current price converted to account currency, i128
            // intermediates (ACD-024). Same-currency holdings resolve to rate 1.0 so
            // the arithmetic is unchanged (MKT-033/034). None when no price is
            // recorded or no usable rate exists for a foreign pair (FXR-034).
            let converted_price: Option<i64> = match (&latest_price, conversion_rate) {
                (Some(latest), Some(rate)) => Some(convert_at_rate(latest.price, rate)),
                _ => None,
            };

            let (
                current_price,
                current_price_date,
                current_price_source,
                unrealized_pnl,
                performance_pct,
            ) = if let Some(ref latest) = latest_price {
                // FXR-030/031/032 — P&L from the converted price; stays None when no
                // usable rate exists (FXR-034).
                let (unrealized_pnl, performance_pct) = match converted_price {
                    Some(converted) => {
                        let unrealized_pnl = ((converted as i128 - holding.average_price as i128)
                            * holding.quantity as i128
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
                    Some(latest.price),
                    stored_date(&latest.date),
                    Some(latest.source.clone()),
                    unrealized_pnl,
                    performance_pct,
                )
            } else {
                (None, None, None, None, None)
            };

            // CSH-094 / FXR-041 / ACD-052 — the holding's market value in account
            // currency: the balance for the Cash Holding (already account currency),
            // converted price × quantity for a priced non-cash holding, its cost with no
            // recorded price (PRF-022A) or no usable rate (FXR-034). Every holding
            // contributes it to the Global Value exactly once.
            let at_cost_in_asset_currency =
                (!is_cash && asset.currency == account.currency).then_some(cost_basis);
            let market_value = if is_cash {
                holding.quantity
            } else {
                converted_price.map_or(cost_basis, |converted| {
                    (holding.quantity as i128 * converted as i128 / QUANTITY_UNIT) as i64
                })
            };
            total_global_value = total_global_value.saturating_add(market_value);

            // DIV-070 — dividends_received: sum of Dividend total_amount for this (account, asset).
            let dividends_received: i64 = *dividends_by_asset.get(&holding.asset_id).unwrap_or(&0);
            // DIV-071 — total_return_pct: (unrealized_pnl + dividends_received) × 100 / cost_basis;
            // None under the same conditions as performance_pct (no price / no usable rate / zero cost basis).
            let total_return_pct: Option<i64> = match unrealized_pnl {
                Some(upnl) if cost_basis != 0 => Some(
                    ((upnl as i128 + dividends_received as i128) * 100_000_000 / cost_basis as i128)
                        as i64,
                ),
                _ => None,
            };
            let management_fees = *management_fees_by_asset
                .get(&holding.asset_id)
                .unwrap_or(&0);
            // FEE-074 — active schedule rate; None for cash and unscheduled assets.
            let fee_rate_percent_micros = fee_rate_by_asset.get(&holding.asset_id).copied();
            // ACD-054 — windowed position returns; the cash row carries all-None.
            let shown_quantity =
                crate::shared::domain::quantity::quantity_text(&holding.asset_id, holding.quantity);
            let period_performance = if is_cash {
                HoldingPeriodPerformance::default()
            } else {
                compute_period_performance(
                    &period_performance_inputs,
                    &holding.asset_id,
                    market_value,
                )
            };
            // HNO-040 — the note rides on the live detail; HNO-030 — the alarm is
            // computed against the same asset-currency current price the detail carries.
            let note = note_by_asset.get(&holding.asset_id);
            let note_alarm_triggered = note
                .map(|note| note.alarm_triggered(current_price))
                .unwrap_or(false);
            // MKT-205/206 — judged on the latest price's observation date.
            let price_outdated = current_price_date
                .map(to_chrono)
                .is_some_and(|date| is_price_outdated(&asset.kind, &asset.class, date, today_date));
            // MKT-231 — the reported splits this account held through without recording;
            // MKT-235 — those that carry a split mark set aside.
            let (unrecorded_splits, marked_splits) = if is_cash {
                (Vec::new(), Vec::new())
            } else {
                let reported = self
                    .asset_service
                    .reported_splits(&holding.asset_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_details: reported_splits failed");
                        AccountError::DatabaseError
                    })?;
                let raw = unrecorded_splits(&all_txs, &holding.asset_id, &reported, today_date);
                split_mark::sort_by_marks(&holding.asset_id, raw, &split_marks)
            };
            let realized_lost = realized_lost_of(&all_txs, &holding.asset_id, None); // WOF-022
            details.push(HoldingDetail {
                asset_id: holding.asset_id,
                asset_name: asset.name,
                asset_reference: asset.reference,
                quantity: shown_quantity,
                average_price: holding.average_price,
                cost_basis,
                realized_pnl: holding.total_realized_pnl,
                realized_lost,
                asset_currency: asset.currency,
                current_price,
                current_price_date,
                current_price_source,
                price_outdated,    // MKT-206
                unrecorded_splits, // MKT-231
                marked_splits,     // MKT-235
                unrealized_pnl,
                performance_pct,
                dividends_received,
                total_return_pct,
                fx_rate_date,
                management_fees, // FEE-052
                market_value,    // ACD-052
                // MKT-143, or its cost with no recorded price (PRF-022A): the cost is in the
                // account's currency, so only an asset in that currency takes it.
                current_value: current_value_of(holding.quantity, current_price)
                    .or(at_cost_in_asset_currency),
                weight_pct: None, // ACD-052 — set once the Global Value is known
                fee_rate_percent_micros, // FEE-074
                period_performance, // ACD-054
                note_text: note.map(|note| note.text.clone()), // HNO-040
                note_threshold_price: note.and_then(|note| note.threshold_price),
                note_threshold_direction: note.and_then(|note| note.threshold_direction),
                note_alarm_triggered, // HNO-030
            });
        }

        // MKT-206 — the account counts its holdings whose price is outdated.
        let outdated_price_count = details.iter().filter(|d| d.price_outdated).count() as i64;

        // ACD-033 — the core's stable order (ADR-027).
        details
            .sort_by(|a, b| holding_order(&a.asset_name, &a.asset_id, &b.asset_name, &b.asset_id));

        // ACD-031 / CSH-093 — total_cost_basis already accumulated above (non-cash only).

        // MKT-040 — sum unrealized_pnl across qualifying holdings; None when none qualify
        let qualifying_pnls: Vec<i64> = details.iter().filter_map(|d| d.unrealized_pnl).collect();
        let total_unrealized_pnl = if qualifying_pnls.is_empty() {
            None
        } else {
            Some(qualifying_pnls.iter().sum())
        };

        // ACD-044/ACD-045 — enrich closed positions with asset metadata
        // Only holdings with last_sold_date set are shown (they're genuinely closed)
        let mut closed_details: Vec<ClosedHoldingDetail> =
            Vec::with_capacity(closed_holdings_raw.len());
        for holding in closed_holdings_raw {
            let Some(last_sold_date) = holding.last_sold_date else {
                continue; // ACD-045: skip qty=0 holdings without a sell date
            };
            let asset = self
                .asset_service
                .get_asset_by_id(&holding.asset_id)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_details: get_asset_by_id failed (closed)");
                    AccountError::DatabaseError
                })?
                .ok_or_else(|| {
                    tracing::error!(target: BACKEND, asset_id = %holding.asset_id, "get_account_details: closed holding references missing asset");
                    AccountError::DatabaseError
                })?;
            // DIV-073 — carry forward dividends received while the position was open.
            let dividends_received = *dividends_by_asset.get(&holding.asset_id).unwrap_or(&0);
            closed_details.push(ClosedHoldingDetail {
                asset_id: holding.asset_id,
                asset_name: asset.name,
                asset_reference: asset.reference,
                realized_pnl: holding.total_realized_pnl,
                dividends_received,
                last_sold_date,
            });
        }

        // ACD-046 — the order of ACD-033.
        closed_details
            .sort_by(|a, b| holding_order(&a.asset_name, &a.asset_id, &b.asset_name, &b.asset_id));

        // DIV-073 — total_dividends_received computed above from the single transaction fetch.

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
            outdated_price_count, // MKT-206
            created_by: self.creator_of(account_id).await?,
        })
    }
}
