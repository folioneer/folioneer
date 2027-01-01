//! A holding's total return (DIV-071).

/// DIV-071 — a holding's total return, in micro-percent: its unrealized gain and the dividends
/// that still count for it, over its cost; none without the gain, or with no cost.
pub(crate) fn total_return_pct(
    unrealized_pnl: Option<i64>,
    dividends_counted: i64,
    cost_basis: i64,
) -> Option<i64> {
    let gain = unrealized_pnl? as i128 + dividends_counted as i128;
    (cost_basis != 0).then(|| (gain * 100_000_000 / cost_basis as i128) as i64)
}
