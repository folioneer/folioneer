//! AGT-103, AGT-104, AGT-105 — the exchange rates an agent reads and records, through the
//! window's currency rates.

use super::*;
use crate::context::currency::{rate_on, rates_of_period, record_rate_by_agent};
use jiff::civil::Date;

impl AgentTools {
    /// AGT-103 — the rate a pair holds at a date, or the closest earlier one; `no_rate`
    /// when it has none up to that date.
    pub(super) async fn get_rate(&self, arguments: &Value) -> Result<Value, Refusal> {
        let (from, to) = pair_of(arguments)?;
        // A date that is not text is refused, never read as today (AGT-043).
        let date = optional_date(arguments, "date")
            .map_err(|_| not_a_date("date"))?
            .unwrap_or_else(today);
        if date > today() {
            return Err(not_a_date("date"));
        }
        let rate = rate_on(&self.currency_service, &from, &to, date)
            .await
            .map_err(refused_rate)?;
        Ok(serde_json::json!({
            "status": if rate.is_some() { "rated" } else { "no_rate" },
            "from": from,
            "to": to,
            "date": date,
            "rate": rate.as_ref().map(rate_row),
        }))
    }

    /// AGT-105 — a pair's rates between two dates, oldest first, one page at a time.
    pub(super) async fn list_rates(&self, arguments: &Value) -> Result<Value, Refusal> {
        let (from, to) = pair_of(arguments)?;
        let bound = |name: &str| -> Result<Option<Date>, Refusal> {
            optional_text(arguments, name)
                .map_err(|_| not_a_date(name))?
                .map(|typed| parse_iso_date(&typed).ok_or_else(|| not_a_date(name)))
                .transpose()
        };
        let (first, last, page) = (bound("from_date")?, bound("to_date")?, page(arguments)?);
        let kept = rates_of_period(&self.currency_service, &from, &to, first, last)
            .await
            .map_err(refused_rate)?;
        let total = kept.len();
        let rates: Vec<Value> = kept
            .iter()
            .skip((page - 1).saturating_mul(RATES_PER_PAGE))
            .take(RATES_PER_PAGE)
            .map(rate_row)
            .collect();
        Ok(serde_json::json!({
            "status": "listed",
            "from": from,
            "to": to,
            "total": total,
            "page": page,
            "pages": total.div_ceil(RATES_PER_PAGE),
            "rates": rates,
        }))
    }

    /// AGT-104 — records the rate an agent gave, through the window form's rules, marked
    /// `Agent`; it takes one place of the session's limit (AGT-047).
    pub(super) async fn record_rate(
        &self,
        granted: &Granted,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let (from, to) = pair_of(arguments)?;
        let rate = amount(arguments, "rate")?;
        let typed = optional_text(arguments, "date")?;
        if !granted.may_record_one_more() {
            return Err(session_limit_reached());
        }
        let date = match typed {
            None => today(),
            Some(typed) => parse_iso_date(&typed)
                .ok_or_else(|| refused_rate(CurrencyError::InvalidDateFormat { date: typed }))?,
        };
        // As a recording (AGT-049): once started, the write runs to its end.
        let service = Arc::clone(&self.currency_service);
        let recorded = spawn_until_recorded(async move {
            record_rate_by_agent(&service, from, to, date, rate).await
        })
        .await
        .map_err(|error| {
            tracing::error!(target: BACKEND, err = ?error, "agent rate: the task ended early");
            portfolio_unreadable()
        })?
        .map_err(refused_rate)?;
        granted.count_recording();
        tracing::info!(target: BACKEND, session = granted.session_id, from = %recorded.from_currency, to = %recorded.to_currency, date = %recorded.date, "agent recorded a rate");
        Ok(serde_json::json!({
            "status": "recorded",
            "from": recorded.from_currency,
            "to": recorded.to_currency,
            "rate": rate_row(&recorded),
        }))
    }
}

/// AGT-105 — rates to a page, as prices are (AGT-075).
pub(in crate::agent_connection) const RATES_PER_PAGE: usize = 100;

/// AGT-103 — the pair a rate tool names, its codes read with case ignored.
fn pair_of(arguments: &Value) -> Result<(String, String), Refusal> {
    Ok((
        text(arguments, "from")?.to_uppercase(),
        text(arguments, "to")?.to_uppercase(),
    ))
}

/// AGT-103 — a rate as the tools give it: its own date, the rate as decimal text
/// (AGT-014) and its source (FXR-100).
fn rate_row(rate: &CurrencyRate) -> Value {
    serde_json::json!({
        "date": rate.date,
        "rate": crate::use_cases::transaction::shared::decimal(rate.rate),
        "source": rate.source,
    })
}

/// FXR-021–023 — the rate's own refusal, with its code.
fn refused_rate(error: CurrencyError) -> Refusal {
    Refusal {
        code: crate::use_cases::transaction::shared::code_of(&error),
        message: error.to_string(),
    }
}
