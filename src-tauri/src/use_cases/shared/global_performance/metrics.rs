//! GPF-031 — the percentages of the aggregation, over the flows of every included account.

use super::*;
use crate::use_cases::shared::valuation::{
    holding_performance_for_span_over_flows, PositionDays, Transfers,
};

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

/// The position of an asset-scoped read: what the included accounts hold together (GPF-031).
pub(super) struct ScopedPosition<'a> {
    asset_id: &'a str,
    transactions: &'a [Transaction],
    days: PositionDays<'a>,
}

impl<'a> ScopedPosition<'a> {
    /// The position the `transactions` of every included account make of `asset_id`.
    pub(super) fn new(
        asset_id: &'a str,
        transactions: &'a [Transaction],
        accounts: &'a [ConvertedAccount],
    ) -> Self {
        let priced = accounts
            .iter()
            .find_map(|account| account.priced_assets.get(asset_id));
        let all: Vec<&Transaction> = transactions.iter().collect();
        Self {
            asset_id,
            transactions,
            days: PositionDays::read(&all, priced, Transfers::StayInside),
        }
    }

    /// PRF-085 — the end of the cumulative metrics: the date the position closed across every
    /// included account, or `period_end` while it is held.
    pub(super) fn cumulative_end(&self, period_end: NaiveDate) -> NaiveDate {
        holding_close_date_as_of(self.transactions, period_end).unwrap_or(period_end)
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
    scope: Option<&ScopedPosition>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> PerformanceMetric {
    match scope {
        None => {
            metric_for_span_over_flows(trades, start_value, end_value, period_start, period_end)
        }
        Some(position) => holding_performance_for_span_over_flows(
            &position.days,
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
pub(super) fn windowed_aggregated_metric(
    trades: &[DatedFlow],
    dividends: &[DatedFlow],
    scope: Option<&ScopedPosition>,
    start_value: i64,
    end_value: i64,
    period_start: NaiveDate,
    period_end: NaiveDate,
) -> Option<PerformanceMetric> {
    if let Some(position) = scope {
        let baseline = period_start.pred_opt()?;
        if !position_held_as_of(position.transactions, position.asset_id, baseline) {
            return None;
        }
    }
    Some(aggregated_metric(
        trades,
        dividends,
        scope,
        start_value,
        end_value,
        period_start,
        period_end,
    ))
}
