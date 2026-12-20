//! ACD-055 — the standard windows a position's performance is measured over.

use crate::core::logger::BACKEND;
use chrono::{Datelike, NaiveDate};

/// The five standard window-start valuation dates for the windowed position
/// returns (ACD-055), all ending today.
pub struct PeriodWindowStarts {
    /// The prior 31 December.
    pub ytd: NaiveDate,
    /// One year before today.
    pub one_year: NaiveDate,
    /// Two years before today.
    pub two_years: NaiveDate,
    /// Five years before today.
    pub five_years: NaiveDate,
    /// Ten years before today.
    pub ten_years: NaiveDate,
}

impl PeriodWindowStarts {
    /// ACD-055 — YTD starts at the prior 31 December; the year windows start
    /// `today − N years`.
    pub fn ending_at(today: NaiveDate) -> Self {
        Self {
            ytd: prior_december_31(today),
            one_year: years_before(today, 1),
            two_years: years_before(today, 2),
            five_years: years_before(today, 5),
            ten_years: years_before(today, 10),
        }
    }

    /// Every window-start date, for FX-rate pre-resolution (FXR-035/042).
    pub fn valuation_dates(&self) -> [NaiveDate; 5] {
        [
            self.ytd,
            self.one_year,
            self.two_years,
            self.five_years,
            self.ten_years,
        ]
    }
}

/// ACD-055 — 31 December of the year before `date`.
fn prior_december_31(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year() - 1, 12, 31).unwrap_or_else(|| {
        tracing::error!(target: BACKEND, year = date.year() - 1, "prior_december_31: unreachable invalid date");
        NaiveDate::MIN
    })
}

/// ACD-055 — `date` moved back `years` calendar years; 29 February clamps to
/// 28 February when the target year is not a leap year.
fn years_before(date: NaiveDate, years: i32) -> NaiveDate {
    let target_year = date.year() - years;
    date.with_year(target_year).unwrap_or_else(|| {
        NaiveDate::from_ymd_opt(target_year, 2, 28).unwrap_or_else(|| {
            tracing::error!(target: BACKEND, target_year, "years_before: unreachable invalid date");
            NaiveDate::MIN
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ACD-055 — 29 February clamps to 28 February when the target year is not a
    // leap year.
    #[test]
    fn years_before_clamps_feb_29_to_feb_28_on_non_leap_target() {
        let leap_day = NaiveDate::from_ymd_opt(2024, 2, 29).expect("valid date");
        assert_eq!(
            years_before(leap_day, 1),
            NaiveDate::from_ymd_opt(2023, 2, 28).expect("valid date")
        );
    }

    // ACD-055 — a leap-year target keeps 29 February intact (no clamp).
    #[test]
    fn years_before_keeps_feb_29_on_leap_target() {
        let leap_day = NaiveDate::from_ymd_opt(2024, 2, 29).expect("valid date");
        assert_eq!(
            years_before(leap_day, 4),
            NaiveDate::from_ymd_opt(2020, 2, 29).expect("valid date")
        );
    }
}
