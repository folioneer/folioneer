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
mod tests {
    use super::*;
    use crate::shared::domain::iso_date::day;

    // ACD-055 — 29 February clamps to 28 February when the target year is not a
    // leap year.
    #[test]
    fn years_before_clamps_feb_29_to_feb_28_on_non_leap_target() {
        let leap_day = day("2024-02-29");
        assert_eq!(years_before(leap_day, 1), day("2023-02-28"));
    }

    // ACD-055 — a leap-year target keeps 29 February intact (no clamp).
    #[test]
    fn years_before_keeps_feb_29_on_leap_target() {
        let leap_day = day("2024-02-29");
        assert_eq!(years_before(leap_day, 4), day("2020-02-29"));
    }
}
