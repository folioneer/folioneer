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
