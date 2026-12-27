//! A calendar date as the application writes it: the one place that reads one from text and
//! writes one as text (ADR-028).

use jiff::civil::Date;

/// Reads a date written `YYYY-MM-DD`, and nothing else: `2026-4-6` names a day too, and so
/// does `20260406`, but neither is how the application writes it.
pub fn parse_iso_date(text: &str) -> Option<Date> {
    stored_date(text).filter(|date| iso_text(*date) == text)
}

/// Writes a date `YYYY-MM-DD`.
pub fn iso_text(date: Date) -> String {
    date.to_string()
}

/// Reads a date the database holds. Until 0.28 a date typed `2026-4-6` was stored as typed:
/// it is read as the day it names.
pub fn stored_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if parts.next().is_some() || ![year, month, day].into_iter().all(digits) {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}

/// A date of a test, written `YYYY-MM-DD`.
#[cfg(test)]
pub fn day(text: &str) -> Date {
    parse_iso_date(text).expect("a date written YYYY-MM-DD")
}

#[cfg(test)]
#[path = "iso_date_tests.rs"]
mod tests;
