//! What the read of an account answers: its holdings, its closed positions and its totals.

use super::period_performance::HoldingPeriodPerformance;
use super::UnrecordedSplit;
use crate::context::account::{AgentRecording, ThresholdDirection};
use crate::context::asset::AssetPriceSource;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;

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
    #[specta(type = Option<String>)]
    pub current_price_date: Option<Date>,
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
    #[specta(type = Option<String>)]
    pub fx_rate_date: Option<Date>,
    /// Cumulative value removed via management fee deductions for this (account, asset),
    /// in account-currency micros (FEE-051/052).
    /// Computed on read as Σ(qty_removed × price_as_of(date)), FXR-converted.
    /// 0 when no management fee transactions have been recorded.
    pub management_fees: i64,
    /// Market value of the holding in account-currency micros (ACD-052) — exactly
    /// its contribution to `total_global_value` (CSH-094): the balance for the Cash
    /// Holding, price × quantity × FX for a priced non-cash holding, its cost for one
    /// with no recorded price (PRF-022A) or no usable rate (FXR-034).
    pub market_value: i64,
    /// Current price × quantity in the asset's own currency, micros (MKT-143); with no
    /// recorded price, the holding's cost when the asset is in the account's currency
    /// (PRF-022A), none otherwise.
    pub current_value: Option<i64>,
    /// Share of `total_global_value` in micro-percent (55 % = 55_000_000, ACD-052).
    /// None when the Global Value is not positive.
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
    /// The date the position closed on ("YYYY-MM-DD", ACD-043, ACD-043A).
    #[specta(type = String)]
    pub last_sold_date: Date,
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
    /// A non-cash holding with no recorded price (PRF-022A) or no usable rate (FXR-034)
    /// contributes its cost.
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
    /// AGT-069 — the agent and the session that created the account; none for the owner's.
    pub created_by: Option<AgentRecording>,
}

/// MKT-143 — current price × quantity in the asset's own currency; None without a price.
pub(super) fn current_value_of(quantity: i64, current_price: Option<i64>) -> Option<i64> {
    current_price.map(|price| (quantity as i128 * price as i128 / QUANTITY_UNIT) as i64)
}

/// ACD-052 — each holding's share of the Global Value in micro-percent; None when the
/// Global Value is not positive.
pub(super) fn assign_weights(details: &mut [HoldingDetail], total_global_value: i64) {
    for detail in details.iter_mut() {
        detail.weight_pct = (total_global_value > 0).then(|| {
            (detail.market_value as i128 * 100_000_000 / total_global_value as i128) as i64
        });
    }
}

/// ACD-033 / ACD-046 (ADR-027) — the core's stable order of an account's holdings: by asset
/// name, compared as written, then by asset identifier.
pub(super) fn holding_order(
    name_a: &str,
    id_a: &str,
    name_b: &str,
    id_b: &str,
) -> std::cmp::Ordering {
    name_a.cmp(name_b).then_with(|| id_a.cmp(id_b))
}
