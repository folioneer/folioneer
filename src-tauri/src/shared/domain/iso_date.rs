//! A calendar date as the application writes it.

use chrono::NaiveDate;

/// Reads a date written `YYYY-MM-DD`, and nothing else: `2026-4-6` names a day too, but stored
/// as written it is a second key for that day, and out of order among the others.
pub fn parse_iso_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|date| date.format("%Y-%m-%d").to_string() == text)
}

#[cfg(test)]
#[path = "iso_date_tests.rs"]
mod tests;
