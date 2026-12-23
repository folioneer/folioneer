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
    /// Replayed one by one: a split rescales what its own account holds.
    accounts: &'a [ConvertedAccount],
    days: PositionDays<'a>,
}

impl<'a> ScopedPosition<'a> {
    /// The position the `accounts`, their transactions those of `asset_id`, make of it.
    pub(super) fn new(asset_id: &'a str, accounts: &'a [ConvertedAccount]) -> Self {
        let priced = accounts
            .iter()
            .find_map(|account| account.priced_assets.get(asset_id));
        let all: Vec<&Transaction> = accounts
            .iter()
            .flat_map(|account| &account.transactions)
            .collect();
        Self {
            asset_id,
            accounts,
            days: PositionDays::read(&all, priced, Transfers::StayInside),
        }
    }

    /// ACD-057, PRF-083 — whether an included account holds the asset at the end of `as_of`.
    fn held_as_of(&self, as_of: NaiveDate) -> bool {
        self.accounts
            .iter()
            .any(|account| position_held_as_of(&account.transactions, self.asset_id, as_of))
    }

    /// PRF-085 — the end of the cumulative metrics: the date the last included account closed
    /// its position, or `period_end` while one of them holds the asset.
    pub(super) fn cumulative_end(&self, period_end: NaiveDate) -> NaiveDate {
        if self.held_as_of(period_end) {
            return period_end;
        }
        self.accounts
            .iter()
            .filter_map(|account| holding_close_date_as_of(&account.transactions, period_end))
            .max()
            .unwrap_or(period_end)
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
        if !position.held_as_of(baseline) {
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
