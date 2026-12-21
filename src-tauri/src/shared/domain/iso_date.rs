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

/// The same day in chrono's type, for the modules that still carry it (#1065). Every day
/// of jiff's years (±9999) is one of chrono's: no day is lost.
pub fn to_chrono(date: Date) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(
        i32::from(date.year()),
        date.month().unsigned_abs().into(),
        date.day().unsigned_abs().into(),
    )
    .unwrap_or_else(|| out_of_range(date, chrono::NaiveDate::MIN))
}

/// The same day from chrono's type, for the modules that still carry it (#1065). Its days
/// come from this computer's clock or from rows the application wrote, all within jiff's
/// years (±9999); one past them is a defect, logged, never a day the core keeps quietly.
pub fn from_chrono(date: chrono::NaiveDate) -> Date {
    use chrono::Datelike;
    i16::try_from(date.year())
        .ok()
        .zip(i8::try_from(date.month()).ok())
        .zip(i8::try_from(date.day()).ok())
        .and_then(|((year, month), day)| Date::new(year, month, day).ok())
        .unwrap_or_else(|| out_of_range(date, Date::MIN))
}

/// A day the other type cannot hold: a defect, told in the log and stopped in a debug build.
fn out_of_range<T>(date: impl std::fmt::Display, fallback: T) -> T {
    tracing::error!(target: crate::core::logger::BACKEND, %date, "BUG: a day past the years both date types hold");
    debug_assert!(false, "a day past the years both date types hold: {date}");
    fallback
}

/// Today on this computer's clock, for what is recorded and entered; a read of the demo takes
/// the core's (`core::today`, DEM-017).
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// A date of a test, written `YYYY-MM-DD`.
#[cfg(test)]
pub fn day(text: &str) -> Date {
    parse_iso_date(text).expect("a date written YYYY-MM-DD")
}

#[cfg(test)]
#[path = "iso_date_tests.rs"]
mod tests;
