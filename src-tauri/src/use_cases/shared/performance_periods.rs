//! The yearly and the monthly rows of one account's performance (PRF-012, PRF-013), built
//! from the per-period terms of `performance`.

use super::performance::{
    annualized_yield_metric, cumulative_metric_end, end_value_for_scope, since_inception_metric,
    windowed_metric_for_scope, PerformancePeriod, SeriesInputs,
};
use super::performance_bridge::{bridge_for_scope, residual_pnl};
use super::valuation::{
    held_at_cost, month_of, month_periods, names_in_order, year_of, year_periods, MonthPeriod,
    ValuedSpan, YearPeriod,
};
use jiff::civil::Date;

/// Builds the yearly series, most-recent first (PRF-012, PRF-040, PRF-041).
pub(super) fn build_yearly(
    inputs: &SeriesInputs<'_>,
    earliest_date: Date,
    today: Date,
) -> Vec<PerformancePeriod> {
    // PRF-040 — the span opens on the period containing the first transaction.
    // PRF-042 — that earliest row has no preceding period, so its
    // period_over_period is None; its performance is carried by since_inception.
    let periods = year_periods(earliest_date, today);
    let first_year = year_of(earliest_date);
    let mut rows = Vec::with_capacity(periods.len());
    let mut previous_end_value: i64 = 0;
    for YearPeriod {
        year,
        period_start,
        period_end,
    } in periods
    {
        let end_value = end_value_for_scope(inputs, period_end);

        let period_over_period = if year == first_year {
            None
        } else {
            windowed_metric_for_scope(
                inputs,
                ValuedSpan {
                    start_value: previous_end_value,
                    end_value,
                    period_start,
                    period_end,
                },
            )
        };
        // PRF-085 — a closed scoped position freezes its cumulative metrics at
        // the close date, so the Dietz weights stop shifting after the close.
        let cumulative_end = cumulative_metric_end(inputs, period_end);
        let since_inception = Some(since_inception_metric(
            inputs,
            end_value,
            earliest_date,
            cumulative_end,
        ));
        // Annualize the cumulative since-inception return over the elapsed years.
        let annualized_yield = since_inception
            .as_ref()
            .and_then(|metric| annualized_yield_metric(metric, earliest_date, cumulative_end));
        let bridge = bridge_for_scope(inputs, period_start, period_end);
        let pnl = residual_pnl(end_value, previous_end_value, &bridge, inputs.asset_scope);

        rows.push(PerformancePeriod {
            year,
            month: None,
            end_value,
            previous_value: previous_end_value,
            cash_flow: bridge.cash_flow,
            asset_flow: bridge.asset_flow,
            dividends: bridge.dividends,
            pnl,
            period_over_period,
            // PRF-037 — year_to_date is omitted on year rows.
            year_to_date: None,
            since_inception,
            // PRF-088 — said once every row is known.
            since_inception_explained: false,
            at_cost: names_in_order(held_at_cost(
                inputs.transactions,
                inputs.priced_assets,
                inputs.asset_scope,
                period_end,
            )),
            annualized_yield,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

/// Builds the monthly series over the full span, most-recent first (PRF-040, PRF-041).
pub(super) fn build_monthly(
    inputs: &SeriesInputs<'_>,
    earliest_date: Date,
    today: Date,
) -> Vec<PerformancePeriod> {
    // PRF-040 — the span opens on the month containing the first transaction.
    // PRF-042 — that earliest row has no preceding period, so its
    // period_over_period is None; its performance is carried by since_inception.
    let periods = month_periods(earliest_date, today);
    let (first_year, first_month) = (year_of(earliest_date), month_of(earliest_date));
    let mut rows = Vec::with_capacity(periods.len());
    let mut previous_end_value: i64 = 0;
    for MonthPeriod {
        year,
        month,
        period_start,
        period_end,
        year_start,
        year_start_baseline,
    } in periods
    {
        let end_value = end_value_for_scope(inputs, period_end);

        let is_first_period = year == first_year && month == first_month;
        let period_over_period = if is_first_period {
            None
        } else {
            windowed_metric_for_scope(
                inputs,
                ValuedSpan {
                    start_value: previous_end_value,
                    end_value,
                    period_start,
                    period_end,
                },
            )
        };

        // PRF-085 — a closed scoped position freezes its cumulative metrics at
        // the close date, so the Dietz weights stop shifting after the close.
        let cumulative_end = cumulative_metric_end(inputs, period_end);

        // PRF-034 — year-to-date baseline is the prior 31 December end value.
        let year_to_date = windowed_metric_for_scope(
            inputs,
            ValuedSpan {
                start_value: end_value_for_scope(inputs, year_start_baseline),
                end_value,
                period_start: year_start,
                period_end: cumulative_end,
            },
        );

        let since_inception = Some(since_inception_metric(
            inputs,
            end_value,
            earliest_date,
            cumulative_end,
        ));
        let bridge = bridge_for_scope(inputs, period_start, period_end);
        let pnl = residual_pnl(end_value, previous_end_value, &bridge, inputs.asset_scope);

        rows.push(PerformancePeriod {
            year,
            month: Some(month as u8),
            end_value,
            previous_value: previous_end_value,
            cash_flow: bridge.cash_flow,
            asset_flow: bridge.asset_flow,
            dividends: bridge.dividends,
            pnl,
            period_over_period,
            year_to_date,
            since_inception,
            // PRF-088 — said once every row is known.
            since_inception_explained: false,
            at_cost: names_in_order(held_at_cost(
                inputs.transactions,
                inputs.priced_assets,
                inputs.asset_scope,
                period_end,
            )),
            // Annualized yield is a year-row concept only.
            annualized_yield: None,
        });
        previous_end_value = end_value;
    }
    rows.reverse();
    rows
}

/// PRF-040A — keeps the rows up to the period containing `ends_on`, their figures unchanged.
pub(super) fn keep_rows_until(rows: &mut Vec<PerformancePeriod>, ends_on: Date) {
    rows.retain(|row| match row.month {
        None => row.year <= year_of(ends_on),
        Some(month) => (row.year, u32::from(month)) <= (year_of(ends_on), month_of(ends_on)),
    });
}
