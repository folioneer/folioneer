//! ACD-054 to ACD-057 — the returns of a holding over the standard windows ending today.

use crate::context::account::{Account, PeriodWindowStarts, Transaction};
use crate::shared::domain::iso_date::to_chrono;
use crate::shared::domain::quantity::QUANTITY_UNIT;
use crate::use_cases::shared::valuation::{
    at_rate, holding_metric_for_span, position_transactions, PricedAsset, RateMap,
};
use chrono::NaiveDate;
use jiff::civil::Date;
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;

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

/// Preloaded inputs shared by every holding's windowed-return computation (ACD-054):
/// the account's full transaction history, the per-asset price histories, the FX
/// rates pre-resolved at the five window-start dates, and the window definitions.
pub(super) struct PeriodPerformanceInputs<'a> {
    pub(super) all_transactions: &'a [Transaction],
    pub(super) priced_assets: &'a HashMap<String, PricedAsset>,
    pub(super) rate_map: &'a RateMap,
    pub(super) account_currency: &'a str,
    pub(super) window_starts: PeriodWindowStarts,
    pub(super) today: NaiveDate,
}

/// ACD-054/056/057 — the five windowed Simple Dietz position returns for one
/// non-cash holding. `end_value` is the holding's `market_value` today (ACD-052).
pub(super) fn compute_period_performance(
    inputs: &PeriodPerformanceInputs<'_>,
    asset_id: &str,
    end_value: i64,
) -> HoldingPeriodPerformance {
    let positioned = position_transactions(inputs.all_transactions, asset_id);
    let asset_transactions: Vec<&Transaction> = positioned.iter().collect();
    let window_pct = |window_start: Date| {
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
    window_start: Date,
) -> Option<i64> {
    let quantity_at_start =
        Account::quantity_held_as_of(inputs.all_transactions, asset_id, window_start);
    // ACD-057 — a window the position was not held through has no figure: the since-start
    // return covers the holding's whole life (TODO-084).
    if quantity_at_start <= 0 {
        return None;
    }
    let priced = inputs.priced_assets.get(asset_id)?;
    // ACD-057 — a held position with no recorded price on or before the
    // window start cannot be valued (PRF-022 carry-forward finds nothing).
    let price = priced.price_as_of(to_chrono(window_start))? as i128;
    let converted_price = if priced.currency == inputs.account_currency {
        price
    } else {
        // ACD-057 / FXR-034 — a foreign position with no usable rate at the
        // window start cannot be valued.
        at_rate(
            price,
            *inputs
                .rate_map
                .get(&(priced.currency.clone(), to_chrono(window_start)))?,
        )
    };
    let value = quantity_at_start as i128 * converted_price / QUANTITY_UNIT;
    debug_assert!(
        value <= i64::MAX as i128 && value >= i64::MIN as i128,
        "window_position_pct start_value i64 overflow: {value}"
    );
    let start_value = value as i64;
    let flow_window_start = to_chrono(window_start.tomorrow().ok()?);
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
