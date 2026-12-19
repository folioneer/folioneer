use crate::context::account::{
    Account, AccountError, AccountServiceContract, HoldingNote, SplitMarkService,
    ThresholdDirection, Transaction, TransactionType, WriteOffReason,
};
use crate::context::asset::{is_price_outdated, AssetPriceSource, AssetServiceContract};
use crate::context::currency::CurrencyService;
use crate::core::cash::{is_cash_asset, system_cash_asset_id};
use crate::core::logger::BACKEND;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use crate::use_cases::shared::unrecorded_split::{unrecorded_splits, UnrecordedSplit};
use crate::use_cases::shared::valuation::{
    at_rate, convert_at_rate, holding_metric_for_span, load_priced_assets, load_rate_map_for_dates,
    market_valued_flow_dates, position_transactions, PricedAsset, RateMap,
};
use chrono::{Datelike, NaiveDate};
use serde::Serialize;
use specta::Type;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::result::Result as StdResult;
use std::sync::Arc;

/// MKT-235 to MKT-238 — the split marks of an account's reported splits.
mod split_mark;

/// Windowed Simple Dietz position returns for one holding, in micro-percent
/// (5.25% = 5_250_000), each over a standard window ending today (ACD-054/055/056).
/// A field is `None` when the window cannot be valued (ACD-057). All fields are
/// `None` for the cash row and in the as-of view (ACD-054).
#[derive(Debug, Default, Serialize, Clone, Type)]
pub struct HoldingPeriodPerformance {
    /// Window starting the prior 31 December (ACD-055).
    pub ytd: Option<i64>,
    /// Window starting one year before today (ACD-055).
    pub one_year: Option<i64>,
    /// Window starting two years before today (ACD-055).
    pub two_years: Option<i64>,
    /// Window starting five years before today (ACD-055).
    pub five_years: Option<i64>,
    /// Window starting ten years before today (ACD-055).
    pub ten_years: Option<i64>,
}

/// Enriched view of a single active holding (quantity > 0) with asset metadata (ACD-020).
#[derive(Debug, Serialize, Clone, Type)]
pub struct HoldingDetail {
    /// ID of the held asset.
    pub asset_id: String,
    /// Display name of the asset.
    pub asset_name: String,
    /// Ticker or user-defined reference.
    pub asset_reference: String,
    /// Current units held, as decimal text (TRX-024B).
    pub quantity: String,
    /// VWAP purchase price in account currency (i64 micro-units, ADR-001).
    pub average_price: i64,
    /// Total cost of position: quantity × average_price / QUANTITY_UNIT (i64 micro-units, ACD-023).
    pub cost_basis: i64,
    /// Sum of realized P&L from all Sell transactions for this asset (i64 micro-units, SEL-042).
    pub realized_pnl: i64,
    /// WOF-022 — the realized P&L of the holding's write-offs whose reason is Lost, included
    /// in `realized_pnl` (account currency, ≤ 0); 0 for cash and in the past-date view.
    pub realized_lost: i64,
    /// ISO 4217 currency code of the asset's native currency (MKT-023).
    pub asset_currency: String,
    /// Most recently dated price for this asset in asset currency (i64 micros). None if no price recorded (MKT-031).
    pub current_price: Option<i64>,
    /// ISO date string of the price observation. None when current_price is None (MKT-031).
    pub current_price_date: Option<String>,
    /// Provenance of `current_price`. None when current_price is None (MKT-142).
    pub current_price_source: Option<AssetPriceSource>,
    /// MKT-205/206 — whether the latest price is outdated for this asset; false without a
    /// price, for cash, and in the read-only view of a past date.
    pub price_outdated: bool,
    /// MKT-231 — the holding's unrecorded splits, oldest first, those that carry a split
    /// mark in the account aside (MKT-235); empty for cash and in the read-only view of a past date.
    pub unrecorded_splits: Vec<UnrecordedSplit>,
    /// MKT-235 / MKT-236 — the splits that carry a split mark in the account and that it
    /// would show unrecorded without it, oldest first; empty for cash and in the read-only view
    /// of a past date.
    pub marked_splits: Vec<UnrecordedSplit>,
    /// Unrealized gain/loss in account currency (i64 micros). None when no price exists, or
    /// when a foreign holding has no usable rate (MKT-033/034, FXR-031/034).
    /// 0 (not None) when current price equals average price (MKT-033).
    pub unrealized_pnl: Option<i64>,
    /// Performance percentage as i64 micros (5.25% = 5_250_000). None when unrealized_pnl is None or cost_basis = 0 (MKT-035).
    /// 0 (not None) when unrealized_pnl is 0 (MKT-035).
    pub performance_pct: Option<i64>,
    /// Sum of dividend cash credited for this (account, asset), in account currency (i64 micros).
    /// 0 when no dividends recorded; always computable (DIV-070).
    pub dividends_received: i64,
    /// Dividend-inclusive total return: (unrealized_pnl + dividends_received) × 100 / cost_basis.
    /// None under the same conditions as performance_pct (DIV-071).
    pub total_return_pct: Option<i64>,
    /// ISO date of the FX rate used to value a foreign holding in the account
    /// currency (FXR-090). `None` for a same-currency holding (no conversion),
    /// a foreign holding with no usable rate, or cash — i.e. present only when a
    /// converted value backed by a real rate is shown.
    pub fx_rate_date: Option<String>,
    /// Cumulative value removed via management fee deductions for this (account, asset),
    /// in account-currency micros (FEE-051/052).
    /// Computed on read as Σ(qty_removed × price_as_of(date)), FXR-converted.
    /// 0 when no management fee transactions have been recorded.
    pub management_fees: i64,
    /// Market value of the holding in account-currency micros (ACD-052) — exactly
    /// its contribution to `total_global_value` (CSH-094): the balance for the Cash
    /// Holding, price × quantity × FX for a priced non-cash holding, its cost for one
    /// with no recorded price (PRF-022A). None when a recorded price has no usable rate
    /// (FXR-034).
    pub market_value: Option<i64>,
    /// Current price × quantity in the asset's own currency, micros (MKT-143); with no
    /// recorded price, the holding's cost when the asset is in the account's currency
    /// (PRF-022A), none otherwise.
    pub current_value: Option<i64>,
    /// Share of `total_global_value` in micro-percent (55 % = 55_000_000, ACD-052).
    /// None when the holding has no market value or the Global Value is not positive.
    pub weight_pct: Option<i64>,
    /// Annual rate of the active recurring fee schedule for this (account, asset),
    /// in micro-percent (1% = 1_000_000, FEE-032). None when no active schedule
    /// exists; always None in the as-of view — the schedule is today's configuration,
    /// not part of the historical reconstruction (FEE-074).
    pub fee_rate_percent_micros: Option<i64>,
    /// Windowed position returns (YTD / 1y / 2y / 5y / 10y) ending today
    /// (ACD-054–057). All fields None for the cash row and in the as-of view.
    pub period_performance: HoldingPeriodPerformance,
    /// Text of the holding note pinned to this (account, asset) pair (HNO-040).
    /// None when no note exists; always None in the as-of view — notes are a
    /// live-view affordance.
    pub note_text: Option<String>,
    /// Alarm threshold of the note as a nominal asset-currency share price in
    /// micros (HNO-031). None when no note or no alarm; always None in the
    /// as-of view (HNO-040).
    pub note_threshold_price: Option<i64>,
    /// Alarm direction of the note relative to its threshold (HNO-030). None
    /// when no note or no alarm; always None in the as-of view (HNO-040).
    pub note_threshold_direction: Option<ThresholdDirection>,
    /// Whether the note's price alarm is currently triggered, computed
    /// statelessly from `current_price` on every live read (HNO-030). False
    /// when no note, no alarm, or no price; always false in the as-of view
    /// (HNO-040).
    pub note_alarm_triggered: bool,
}

/// Enriched view of a fully-closed position (quantity == 0, ACD-044).
#[derive(Debug, Serialize, Clone, Type)]
pub struct ClosedHoldingDetail {
    /// ID of the previously held asset.
    pub asset_id: String,
    /// Display name of the asset.
    pub asset_name: String,
    /// Ticker or user-defined reference.
    pub asset_reference: String,
    /// Total realized P&L for this position (micro-units, ACD-045).
    pub realized_pnl: i64,
    /// Total dividends received over the life of this position (micro-units, DIV-073).
    pub dividends_received: i64,
    /// ISO date of the most recent sell for this position ("YYYY-MM-DD", ACD-043).
    pub last_sold_date: String,
}

/// Top-level response for the get_account_details command (ACD spec).
#[derive(Debug, Serialize, Clone, Type)]
pub struct AccountDetailsResponse {
    /// Display name of the account (ACD-032).
    pub account_name: String,
    /// Active holdings (quantity > 0), in the order of ACD-033 (ACD-020).
    pub holdings: Vec<HoldingDetail>,
    /// Closed positions (quantity == 0), in the order of ACD-046 (ACD-044).
    pub closed_holdings: Vec<ClosedHoldingDetail>,
    /// Total holding count regardless of quantity (ACD-034).
    pub total_holding_count: i64,
    /// Sum of cost_basis across all active holdings, 0 if none (ACD-031).
    pub total_cost_basis: i64,
    /// Sum of total_realized_pnl across ALL holdings (active + closed), 0 if none (ACD-047).
    pub total_realized_pnl: i64,
    /// Sum of unrealized_pnl across priced active holdings (foreign holdings converted to
    /// account currency, FXR-040). None when none qualify (MKT-040).
    pub total_unrealized_pnl: Option<i64>,
    /// Total economic value of the account in account-currency micros (CSH-094):
    /// `cash_holding.quantity + Σ_h (h.quantity × latest_price(h))` over non-cash active holdings.
    /// Unpriced non-cash holdings contribute 0 (no fallback to `average_price`).
    /// Returns 0 when no Cash Holding and no priced non-cash holdings.
    pub total_global_value: i64,
    /// Sum of dividend cash credited across all of the account's dividend transactions, in account
    /// currency (i64 micros). 0 when none (DIV-073).
    pub total_dividends_received: i64,
    /// Sum of every management fee deduction's value across the account, closed holdings
    /// included, in account-currency micros (FEE-053, FEE-072/073).
    /// 0 when no management fee transactions have been recorded.
    pub total_management_fees: i64,
    /// Net external cash input since inception: Σ Deposit − Σ Withdrawal amounts, in
    /// account-currency micros (ACD-053). Negative when withdrawals exceed deposits.
    /// The as-of view counts only transactions dated on or before the as-of date.
    pub total_net_cash_input: i64,
    /// ACD-058 — the capital brought in: the net cash input plus every opening balance and
    /// transfer in at its recorded cost, less every transfer out at its cost, in
    /// account-currency micros; in the as-of view, up to that date.
    pub total_capital_brought_in: i64,
    /// MKT-206 — how many active holdings have an outdated price (MKT-205); 0 in the
    /// read-only view of a past date.
    pub outdated_price_count: i64,
}

/// MKT-143 — current price × quantity in the asset's own currency; None without a price.
fn current_value_of(quantity: i64, current_price: Option<i64>) -> Option<i64> {
    current_price.map(|price| (quantity as i128 * price as i128 / QUANTITY_UNIT) as i64)
}

/// ACD-052 — each holding's share of the Global Value in micro-percent; None when the
/// holding has no market value or the Global Value is not positive.
fn assign_weights(details: &mut [HoldingDetail], total_global_value: i64) {
    for detail in details.iter_mut() {
        detail.weight_pct = match detail.market_value {
            Some(value) if total_global_value > 0 => {
                Some((value as i128 * 100_000_000 / total_global_value as i128) as i64)
            }
            _ => None,
        };
    }
}

/// ACD-033 / ACD-046 (ADR-027) — the core's stable order of an account's holdings: by asset
/// name, compared as written, then by asset identifier.
fn holding_order(name_a: &str, id_a: &str, name_b: &str, id_b: &str) -> std::cmp::Ordering {
    name_a.cmp(name_b).then_with(|| id_a.cmp(id_b))
}

/// Orchestrates a cross-context read of account + asset data (B18, B24).
pub struct AccountDetailsUseCase {
    account_service: Arc<dyn AccountServiceContract>,
    asset_service: Arc<dyn AssetServiceContract>,
    currency_service: Arc<CurrencyService>,
    /// The accounts' split marks (MKT-235). Optional as the account service's own children
    /// are: a use case built without them (the demo, a test of another rule) reads no split
    /// as marked and refuses to mark one.
    split_marks: Option<Arc<SplitMarkService>>,
}

impl AccountDetailsUseCase {
    /// Creates a new use case instance. The currency service is the valuation
    /// read port for foreign-currency holdings (FXR-030/035).
    pub fn new(
        account_service: Arc<dyn AccountServiceContract>,
        asset_service: Arc<dyn AssetServiceContract>,
        currency_service: Arc<CurrencyService>,
    ) -> Self {
        Self {
            account_service,
            asset_service,
            currency_service,
            split_marks: None,
        }
    }

    /// The use case reading and writing the accounts' split marks (MKT-235); without them,
    /// no split carries one.
    pub fn with_split_marks(mut self, split_marks: Arc<SplitMarkService>) -> Self {
        self.split_marks = Some(split_marks);
        self
    }

    /// Builds an AccountDetailsResponse for the given account (ACD-012 to ACD-050).
    ///
    /// `as_of_date` selects the valuation date: `None` is the live view (holdings
    /// as they stand today), `Some("YYYY-MM-DD")` reconstructs the account as it
    /// stood on a past date (read-only). The as-of date must be a valid ISO date
    /// not in the future (`InvalidDate` / `DateInFuture`).
    pub async fn get_account_details(
        &self,
        account_id: &str,
        as_of_date: Option<&str>,
    ) -> StdResult<AccountDetailsResponse, AccountError> {
        match as_of_date {
            None => self.get_account_details_live(account_id).await,
            Some(date) => self.get_account_details_as_of(account_id, date).await,
        }
    }

    /// Live view: holdings as they stand today, read from the stored Holding
    /// aggregates (ACD-012 to ACD-050).
    async fn get_account_details_live(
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
        let (management_fees_by_asset, total_management_fees) = self
            .compute_management_fees(&all_txs, &account.currency, None)
            .await?;

        // FEE-074 — annual rate of the active fee schedule per asset for this account.
        let fee_rate_by_asset: HashMap<String, i64> = self
            .account_service
            .list_active_fee_schedules_for_account(account_id)
            .await?
            .into_iter()
            .map(|schedule| (schedule.asset_id, schedule.annual_rate_percent_micros))
            .collect();

        // MKT-235 — the account's split marks (live view only).
        let split_marks = self.marks_of(account_id).await?;

        // HNO-040 — holding notes per asset for this account (live view only).
        let note_by_asset: HashMap<String, HoldingNote> = self
            .account_service
            .get_holding_notes(account_id)
            .await?
            .into_iter()
            .map(|note| (note.asset_id.clone(), note))
            .collect();

        // FXR-035 — valuation date for resolving FX rates is "today"; the
        // write-guard (FXR-022) forbids future-dated rates, so the latest rate
        // on or before today is simply the latest recorded rate.
        let today_date = crate::core::today();
        let today = today_date.format("%Y-%m-%d").to_string();

        // ACD-054/055 — the windowed position returns value each holding at the
        // five window-start dates, so historical prices and FX rates for those
        // dates are preloaded once for all holdings.
        let window_starts = PeriodWindowStarts::ending_at(today_date);
        let priced_assets = load_priced_assets(self.asset_service.as_ref(), &all_txs).await?;
        // PRF-086 — opening balances are valued at their entry date inside the
        // window flows, so those dates join the pre-resolved set.
        let mut window_rate_dates: BTreeSet<NaiveDate> =
            window_starts.valuation_dates().into_iter().collect();
        window_rate_dates.extend(market_valued_flow_dates(&all_txs));
        let window_rate_dates: Vec<NaiveDate> = window_rate_dates.into_iter().collect();
        let window_rate_map = load_rate_map_for_dates(
            &self.currency_service,
            &priced_assets,
            &account.currency,
            &window_rate_dates,
        )
        .await?;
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
                self.currency_service
                    .resolve_rate(&asset.currency, &account.currency, &today)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, asset_id = %holding.asset_id, err = ?e, "get_account_details: resolve_rate failed");
                        AccountError::DatabaseError
                    })?
            };
            let conversion_rate: Option<i64> =
                resolved_rate.as_ref().map(|resolved| resolved.rate_micros);
            // FXR-090 — date of the FX rate used; None for identity (same-currency)
            // and no-rate holdings, so the staleness label shows only on a
            // converted foreign value.
            let fx_rate_date: Option<String> =
                resolved_rate.and_then(|resolved| resolved.rate_date);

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
                    Some(latest.date.clone()),
                    Some(latest.source.clone()),
                    unrealized_pnl,
                    performance_pct,
                )
            } else {
                (None, None, None, None, None)
            };

            // CSH-094 / FXR-041 / ACD-052 — the holding's market value in account
            // currency: the balance for the Cash Holding (already account currency),
            // converted price × quantity for a priced non-cash holding, None when no
            // price or no usable rate (FXR-034). Every valued holding contributes it
            // to the Global Value exactly once.
            // PRF-022A — a holding with no recorded price is worth its cost; the price
            // shown stays none.
            let at_cost = (!is_cash && latest_price.is_none()).then_some(cost_basis);
            let at_cost_in_asset_currency = at_cost.filter(|_| asset.currency == account.currency);
            let market_value: Option<i64> = if is_cash {
                Some(holding.quantity)
            } else {
                converted_price
                    .map(|converted| {
                        (holding.quantity as i128 * converted as i128 / QUANTITY_UNIT) as i64
                    })
                    .or(at_cost)
            };
            if let Some(value) = market_value {
                total_global_value = total_global_value.saturating_add(value);
            }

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
                .as_deref()
                .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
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
        })
    }

    /// FEE-051/052/053 — cumulative management-fee value per `(account, asset)` and the
    /// account total, in account currency. Each `ManagementFee` transaction is valued at the
    /// carry-forward recorded price as of its own date (PRF-022); it contributes 0 when no
    /// price is recorded on or before that date (FEE-054) or no usable FX rate exists
    /// (FEE-073). When `as_of` is `Some`, only fees dated on or before it are counted (FEE-072).
    async fn compute_management_fees(
        &self,
        all_txs: &[Transaction],
        account_currency: &str,
        as_of: Option<&str>,
    ) -> StdResult<(HashMap<String, i64>, i64), AccountError> {
        let mut by_asset: HashMap<String, i64> = HashMap::new();
        let mut total: i64 = 0;
        for t in all_txs {
            if t.transaction_type != TransactionType::ManagementFee {
                continue;
            }
            if let Some(as_of) = as_of {
                if t.date.as_str() > as_of {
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
            // PRF-022 carry-forward: latest recorded price dated ≤ the fee's date (prices are date-desc).
            let Some(price) = prices.iter().find(|p| p.date.as_str() <= t.date.as_str()) else {
                continue; // FEE-054 — no recorded price → contributes 0
            };
            let value_asset_ccy = (t.quantity as i128 * price.price as i128 / QUANTITY_UNIT) as i64;
            let fee_value = if asset.currency == account_currency {
                value_asset_ccy
            } else {
                match self
                    .currency_service
                    .resolve_rate(&asset.currency, account_currency, &t.date)
                    .await
                    .map_err(|e| {
                        tracing::error!(target: BACKEND, err = ?e, "compute_management_fees: resolve_rate failed");
                        AccountError::DatabaseError
                    })? {
                    // FEE-073 — convert the fee value to account currency as of the fee's date.
                    Some(resolved) => convert_at_rate(value_asset_ccy, resolved.rate_micros),
                    // FEE-073/054 — no usable rate → contributes 0.
                    None => 0,
                }
            };
            let entry = by_asset.entry(t.asset_id.clone()).or_insert(0);
            *entry = entry.saturating_add(fee_value);
            total = total.saturating_add(fee_value);
        }
        Ok((by_asset, total))
    }

    /// As-of view: reconstructs the account exactly as it stood on `as_of_date`
    /// from the transaction history (read-only). Mirrors the live view's DTO and
    /// arithmetic (i128 intermediates, Option-on-missing-price/FX), substituting
    /// per-asset replay for the stored Holding aggregates and carry-forward
    /// price/FX lookups for the live "latest" ones.
    async fn get_account_details_as_of(
        &self,
        account_id: &str,
        as_of_date: &str,
    ) -> StdResult<AccountDetailsResponse, AccountError> {
        // Validate the date: ISO YYYY-MM-DD, not in the future.
        let as_of = NaiveDate::parse_from_str(as_of_date, "%Y-%m-%d")
            .map_err(|_| AccountError::InvalidDate)?;
        if as_of > crate::core::today() {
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
            if t.date.as_str() > as_of_date {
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
        let (management_fees_by_asset, total_management_fees) = self
            .compute_management_fees(&all_txs, &account.currency, Some(as_of_date))
            .await?;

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
            if is_cash_asset(asset_id) || transaction.date.as_str() > as_of_date {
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
            let resolved_rate = self
                .currency_service
                .resolve_rate(&asset.currency, &account.currency, as_of_date)
                .await
                .map_err(|e| {
                    tracing::error!(target: BACKEND, asset_id = %asset_id, err = ?e, "get_account_details_as_of: resolve_rate failed");
                    AccountError::DatabaseError
                })?;
            let conversion_rate: Option<i64> =
                resolved_rate.as_ref().map(|resolved| resolved.rate_micros);
            let fx_rate_date: Option<String> =
                resolved_rate.and_then(|resolved| resolved.rate_date);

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
            let price_as_of = prices.iter().find(|p| p.date.as_str() <= as_of_date);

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
                    Some(price.date.clone()),
                    Some(price.source.clone()),
                    unrealized_pnl,
                    performance_pct,
                )
            } else {
                (None, None, None, None, None)
            };

            // CSH-094 / FXR-041 / ACD-052 — market value in account currency as of
            // the date; a priced holding contributes it to the Global Value, a
            // holding with no price or no usable rate carries None.
            // PRF-022A — a holding with no recorded price as of the date is worth its cost.
            let at_cost = price_as_of.is_none().then_some(cost_basis);
            let at_cost_in_asset_currency = at_cost.filter(|_| asset.currency == account.currency);
            let market_value: Option<i64> = converted_price
                .map(|converted| {
                    (reconstruction.quantity as i128 * converted as i128 / QUANTITY_UNIT) as i64
                })
                .or(at_cost);
            if let Some(value) = market_value {
                total_global_value = total_global_value.saturating_add(value);
            }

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
                market_value: Some(cash_balance), // ACD-052 — cash value is its balance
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
        })
    }
}

/// The five standard window-start valuation dates for the windowed position
/// returns (ACD-055), all ending today.
struct PeriodWindowStarts {
    ytd: NaiveDate,
    one_year: NaiveDate,
    two_years: NaiveDate,
    five_years: NaiveDate,
    ten_years: NaiveDate,
}

impl PeriodWindowStarts {
    /// ACD-055 — YTD starts at the prior 31 December; the year windows start
    /// `today − N years`.
    fn ending_at(today: NaiveDate) -> Self {
        Self {
            ytd: prior_december_31(today),
            one_year: years_before(today, 1),
            two_years: years_before(today, 2),
            five_years: years_before(today, 5),
            ten_years: years_before(today, 10),
        }
    }

    /// Every window-start date, for FX-rate pre-resolution (FXR-035/042).
    fn valuation_dates(&self) -> [NaiveDate; 5] {
        [
            self.ytd,
            self.one_year,
            self.two_years,
            self.five_years,
            self.ten_years,
        ]
    }
}

/// ACD-055 — 31 December of the year before `date`.
fn prior_december_31(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year() - 1, 12, 31).unwrap_or_else(|| {
        tracing::error!(target: BACKEND, year = date.year() - 1, "prior_december_31: unreachable invalid date");
        NaiveDate::MIN
    })
}

/// ACD-055 — `date` moved back `years` calendar years; 29 February clamps to
/// 28 February when the target year is not a leap year.
fn years_before(date: NaiveDate, years: i32) -> NaiveDate {
    let target_year = date.year() - years;
    date.with_year(target_year).unwrap_or_else(|| {
        NaiveDate::from_ymd_opt(target_year, 2, 28).unwrap_or_else(|| {
            tracing::error!(target: BACKEND, target_year, "years_before: unreachable invalid date");
            NaiveDate::MIN
        })
    })
}

/// Preloaded inputs shared by every holding's windowed-return computation (ACD-054):
/// the account's full transaction history, the per-asset price histories, the FX
/// rates pre-resolved at the five window-start dates, and the window definitions.
struct PeriodPerformanceInputs<'a> {
    all_transactions: &'a [Transaction],
    priced_assets: &'a HashMap<String, PricedAsset>,
    rate_map: &'a RateMap,
    account_currency: &'a str,
    window_starts: PeriodWindowStarts,
    today: NaiveDate,
}

/// ACD-054/056/057 — the five windowed Simple Dietz position returns for one
/// non-cash holding. `end_value` is the holding's `market_value` today (ACD-052);
/// `None` means the position cannot be valued today, so every window is `None`.
fn compute_period_performance(
    inputs: &PeriodPerformanceInputs<'_>,
    asset_id: &str,
    end_value: Option<i64>,
) -> HoldingPeriodPerformance {
    let Some(end_value) = end_value else {
        return HoldingPeriodPerformance::default();
    };
    let positioned = position_transactions(inputs.all_transactions, asset_id);
    let asset_transactions: Vec<&Transaction> = positioned.iter().collect();
    let window_pct = |window_start: NaiveDate| {
        window_position_pct(
            inputs,
            &asset_transactions,
            asset_id,
            end_value,
            window_start,
        )
    };
    HoldingPeriodPerformance {
        ytd: window_pct(inputs.window_starts.ytd),
        one_year: window_pct(inputs.window_starts.one_year),
        two_years: window_pct(inputs.window_starts.two_years),
        five_years: window_pct(inputs.window_starts.five_years),
        ten_years: window_pct(inputs.window_starts.ten_years),
    }
}

/// ACD-056 — one window's Simple Dietz position return, in micro-percent. The
/// window start is the baseline valuation date: the position standing at the end
/// of that day, valued at the carry-forward price and FX rate as of it (i128
/// intermediates), is the start value. Flows dated exactly on the window start
/// are already inside that baseline position, so the flow window opens the day
/// after and runs through today. Returns `None` per ACD-057.
fn window_position_pct(
    inputs: &PeriodPerformanceInputs<'_>,
    asset_transactions: &[&Transaction],
    asset_id: &str,
    end_value: i64,
    window_start: NaiveDate,
) -> Option<i64> {
    let quantity_at_start = Account::quantity_held_as_of(
        inputs.all_transactions,
        asset_id,
        &window_start.format("%Y-%m-%d").to_string(),
    );
    // ACD-057 — a window the position was not held through has no figure: the since-start
    // return covers the holding's whole life (TODO-084).
    if quantity_at_start <= 0 {
        return None;
    }
    let priced = inputs.priced_assets.get(asset_id)?;
    // ACD-057 — a held position with no recorded price on or before the
    // window start cannot be valued (PRF-022 carry-forward finds nothing).
    let price = priced.price_as_of(window_start)? as i128;
    let converted_price = if priced.currency == inputs.account_currency {
        price
    } else {
        // ACD-057 / FXR-034 — a foreign position with no usable rate at the
        // window start cannot be valued.
        at_rate(
            price,
            *inputs
                .rate_map
                .get(&(priced.currency.clone(), window_start))?,
        )
    };
    let value = quantity_at_start as i128 * converted_price / QUANTITY_UNIT;
    debug_assert!(
        value <= i64::MAX as i128 && value >= i64::MIN as i128,
        "window_position_pct start_value i64 overflow: {value}"
    );
    let start_value = value as i64;
    let flow_window_start = window_start.succ_opt()?;
    holding_metric_for_span(
        asset_transactions,
        inputs.priced_assets,
        inputs.rate_map,
        inputs.account_currency,
        start_value,
        end_value,
        flow_window_start,
        inputs.today,
    )
}

/// WOF-022 — the realized P&L of the write-offs of `asset_id` whose reason is Lost, dated on
/// or before `as_of` when given.
fn realized_lost_of(transactions: &[Transaction], asset_id: &str, as_of: Option<&str>) -> i64 {
    transactions
        .iter()
        .filter(|transaction| {
            transaction.asset_id == asset_id
                && as_of.is_none_or(|date| transaction.date.as_str() <= date)
                && transaction.transaction_type == TransactionType::WriteOff
                && transaction.write_off_reason == Some(WriteOffReason::Lost)
        })
        .filter_map(|transaction| transaction.realized_pnl)
        .sum()
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
