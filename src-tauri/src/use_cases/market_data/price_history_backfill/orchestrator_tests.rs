use super::*;

fn date(iso: &str) -> NaiveDate {
    NaiveDate::parse_from_str(iso, "%Y-%m-%d").expect("valid ISO date")
}

// MKT-193 — a period shorter than a year is one window.
#[test]
fn held_period_windows_keeps_a_short_period_in_one_window() {
    assert_eq!(
        held_period_windows(date("2024-01-10"), date("2024-03-05")),
        vec![(date("2024-01-10"), date("2024-03-05"))]
    );
}

// MKT-193 — a longer period is split into consecutive windows of 365 days,
// the last one ending on the period's last day.
#[test]
fn held_period_windows_splits_a_long_period_into_consecutive_year_windows() {
    assert_eq!(
        held_period_windows(date("2022-01-01"), date("2024-06-30")),
        vec![
            (date("2022-01-01"), date("2022-12-31")),
            (date("2023-01-01"), date("2023-12-31")),
            (date("2024-01-01"), date("2024-06-30")),
        ]
    );
}

// MKT-193 — a period of a single day is one window of that day.
#[test]
fn held_period_windows_of_a_single_day_is_that_day() {
    assert_eq!(
        held_period_windows(date("2024-06-30"), date("2024-06-30")),
        vec![(date("2024-06-30"), date("2024-06-30"))]
    );
}
