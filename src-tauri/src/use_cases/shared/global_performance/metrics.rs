//! GPF-031 — the percentages of the aggregation, over the flows of every included account.

use super::*;

/// The converted Simple Dietz flow set of the whole aggregation (GPF-030):
/// every included account's trade flows — lifetime and windowed variants — and,
/// in asset scope, dividend flows, concatenated.
pub(super) struct AggregatedFlows {
    /// Lifetime trades: opening balances at typed cost (PRF-035).
    pub(super) trades: Vec<DatedFlow>,
    /// Windowed trades: opening balances at entry-date market value (PRF-086).
    pub(super) windowed_trades: Vec<DatedFlow>,
    pub(super) dividends: Vec<DatedFlow>,
}

pub(super) fn aggregated_flows(accounts: &[ConvertedAccount]) -> AggregatedFlows {
    let mut trades = Vec::new();
    let mut windowed_trades = Vec::new();
    let mut dividends = Vec::new();
    for account in accounts {
        trades.extend(account.trade_flows.iter().copied());
        windowed_trades.extend(account.windowed_trade_flows.iter().copied());
        dividends.extend(account.dividend_flows.iter().copied());
    }
    AggregatedFlows {
        trades,
        windowed_trades,
        dividends,
    }
}

/// GPF-031 — the span metric of the aggregation, over the given converted trade
/// set (`flows.windowed_trades` for calendar windows per PRF-086,
/// `flows.trades` for lifetime metrics per PRF-035): the PRF-031/032 account
/// Dietz, or the PRF-083 position Dietz (dividends added to gain) in asset
/// scope.
pub(super) fn aggregated_metric(
    trades: &[DatedFlow],
    dividends: &[DatedFlow],
    asset_scope: Option<&str>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    match asset_scope {
        None => {
            metric_for_span_over_flows(trades, start_value, end_value, period_start, period_end)
        }
        Some(_) => holding_performance_for_span_over_flows(
            trades,
            dividends,
            start_value,
            end_value,
            period_start,
            period_end,
        ),
    }
}

/// PRF-083, ACD-057 — a calendar-window metric of the aggregation: in asset scope, a
/// window whose baseline day (the end of the day before `period_start`) finds the
/// position holding nothing across the included accounts has no figure.
#[allow(clippy::too_many_arguments)]
pub(super) fn windowed_aggregated_metric(
    scoped_transactions: &[Transaction],
    trades: &[DatedFlow],
    dividends: &[DatedFlow],
    asset_scope: Option<&str>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> Option<PerformanceMetric> {
    if let Some(asset_id) = asset_scope {
        let baseline = period_start.pred_opt()?;
        if !position_held_as_of(scoped_transactions, asset_id, baseline) {
            return None;
        }
    }
    Some(aggregated_metric(
        trades,
        dividends,
        asset_scope,
        start_value,
        end_value,
        period_start,
        period_end,
    ))
}
