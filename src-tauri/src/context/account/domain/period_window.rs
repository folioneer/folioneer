//! ACD-055 — the standard windows a position's performance is measured over.

use jiff::civil::{date, Date};
use jiff::ToSpan;

/// The five standard window-start valuation dates for the windowed position
/// returns (ACD-055), all ending today.
pub struct PeriodWindowStarts {
    /// The prior 31 December.
    pub ytd: Date,
    /// One year before today.
    pub one_year: Date,
    /// Two years before today.
    pub two_years: Date,
    /// Five years before today.
    pub five_years: Date,
    /// Ten years before today.
    pub ten_years: Date,
}

impl PeriodWindowStarts {
    /// ACD-055 — YTD starts at the prior 31 December; the year windows start
    /// `today − N years`.
    pub fn ending_at(today: Date) -> Self {
        Self {
            ytd: prior_december_31(today),
            one_year: years_before(today, 1),
            two_years: years_before(today, 2),
            five_years: years_before(today, 5),
            ten_years: years_before(today, 10),
        }
    }

    /// Every window-start date, for FX-rate pre-resolution (FXR-035/042).
    pub fn valuation_dates(&self) -> [Date; 5] {
        [
            self.ytd,
            self.one_year,
            self.two_years,
            self.five_years,
            self.ten_years,
        ]
    }
}

/// ACD-055 — 31 December of the year before `day`.
fn prior_december_31(day: Date) -> Date {
    date(day.year() - 1, 12, 31)
}

/// ACD-055 — `day` moved back `years` calendar years; 29 February clamps to
/// 28 February when the target year is not a leap year.
fn years_before(day: Date, years: i32) -> Date {
    day.saturating_sub(years.years())
}

#[cfg(test)]
#[path = "period_window_tests.rs"]
mod tests;
