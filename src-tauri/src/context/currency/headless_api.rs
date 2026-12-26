//! The exchange rates for the AI agent (AGT-103, AGT-104, AGT-105): what `api.rs` is to the
//! window.

use jiff::civil::Date;

use super::{CurrencyError, CurrencyRate, CurrencyService};
use crate::shared::domain::iso_date::iso_text;

/// AGT-103 — the rate the pair holds on `date` or the closest earlier one, or none.
pub async fn rate_on(
    currencies: &CurrencyService,
    from: &str,
    to: &str,
    date: Date,
) -> Result<Option<CurrencyRate>, CurrencyError> {
    currencies.rate_as_of(from, to, &iso_text(date)).await
}

/// AGT-105 — the pair's rates whose dates the two optional bounds keep, both included, oldest
/// first.
pub async fn rates_of_period(
    currencies: &CurrencyService,
    from: &str,
    to: &str,
    first: Option<Date>,
    last: Option<Date>,
) -> Result<Vec<CurrencyRate>, CurrencyError> {
    let (first, last) = (first.map(iso_text), last.map(iso_text));
    currencies
        .rates_between(from, to, first.as_deref(), last.as_deref())
        .await
}

/// AGT-104 — records the rate an agent gave, with the source `Agent`.
pub async fn record_rate_by_agent(
    currencies: &CurrencyService,
    from: String,
    to: String,
    date: Date,
    rate: i64,
) -> Result<CurrencyRate, CurrencyError> {
    currencies
        .record_currency_rate_by_agent(from, to, iso_text(date), rate)
        .await
}
