//! The span a performance is measured over, with the value at each of its ends.

use jiff::civil::Date;

/// The window `[period_start, period_end]` a Simple Dietz metric is computed over, and
/// what the account, the portfolio or the position was worth when it opened and when it
/// closed (PRF-031).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ValuedSpan {
    /// The value the span opens at.
    pub(crate) start_value: i64,
    /// The value the span closes at.
    pub(crate) end_value: i64,
    /// Its first day.
    pub(crate) period_start: Date,
    /// Its last day.
    pub(crate) period_end: Date,
}
