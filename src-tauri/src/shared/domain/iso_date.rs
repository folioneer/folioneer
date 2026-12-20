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
    if parts.next().is_some() {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}

/// The same day in chrono's type, for the modules that still carry it (#1065).
pub fn to_chrono(date: Date) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(
        i32::from(date.year()),
        date.month().unsigned_abs().into(),
        date.day().unsigned_abs().into(),
    )
    .unwrap_or(chrono::NaiveDate::MIN)
}

/// The same day from chrono's type, for the modules that still carry it (#1065).
pub fn from_chrono(date: chrono::NaiveDate) -> Date {
    parse_iso_date(&date.format("%Y-%m-%d").to_string()).unwrap_or(Date::MIN)
}

/// A date of a test, written `YYYY-MM-DD`.
#[cfg(test)]
pub fn day(text: &str) -> Date {
    parse_iso_date(text).expect("a date written YYYY-MM-DD")
}

#[cfg(test)]
#[path = "iso_date_tests.rs"]
mod tests;
