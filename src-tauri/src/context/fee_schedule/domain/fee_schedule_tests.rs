use super::*;
use crate::shared::domain::iso_date::day;

// FEE-048 — same (account, asset, period) always yields the same id, so a period
// generated twice is one transaction. The value is written out (SHA-256, computed apart):
// the ids already in a portfolio must come out the same in every version.
#[test]
fn generated_deduction_id_is_stable_for_the_same_holding_and_period() {
    let first = generated_deduction_id("acc-1", "asset-1", day("2026-08-31"));
    assert_eq!(first, "fee-653e65a685916651ca6bc96a6c59a487");
}

// FEE-048 — a different period boundary yields a different id.
#[test]
fn generated_deduction_id_differs_for_a_different_period() {
    let august = generated_deduction_id("acc-1", "asset-1", day("2026-08-31"));
    let september = generated_deduction_id("acc-1", "asset-1", day("2026-09-30"));
    assert_ne!(august, september);
}

// FEE-048 — a different holding (account or asset) yields a different id for the same
// period.
#[test]
fn generated_deduction_id_differs_for_a_different_holding() {
    let one = generated_deduction_id("acc-1", "asset-1", day("2026-08-31"));
    let other = generated_deduction_id("acc-2", "asset-1", day("2026-08-31"));
    assert_ne!(one, other);
}

// FEE-040 / FEE-061 — the last period completed on a day: its own when the day ends a
// period, otherwise the one before, across a year's start.
#[test]
fn fee_040_the_last_completed_period_ends_on_or_before_the_day() {
    let on = jiff::civil::date;
    for (frequency, today, expected) in [
        (FeeFrequency::Monthly, on(2025, 3, 15), on(2025, 2, 28)),
        (FeeFrequency::Monthly, on(2025, 3, 31), on(2025, 3, 31)),
        (FeeFrequency::Monthly, on(2025, 1, 1), on(2024, 12, 31)),
        (FeeFrequency::Quarterly, on(2025, 5, 20), on(2025, 3, 31)),
        (FeeFrequency::Quarterly, on(2025, 2, 1), on(2024, 12, 31)),
        (FeeFrequency::Quarterly, on(2025, 6, 30), on(2025, 6, 30)),
        (FeeFrequency::Annually, on(2025, 7, 4), on(2024, 12, 31)),
        (FeeFrequency::Annually, on(2025, 12, 31), on(2025, 12, 31)),
    ] {
        assert_eq!(
            frequency.last_completed_period_end(today),
            Some(expected),
            "{frequency} on {today}"
        );
    }
}

// FEE-061 — a schedule switched back on passes the periods completed while paused, and
// never goes back.
#[test]
fn fee_061_a_resumed_schedule_passes_the_periods_of_its_pause() {
    let today = day("2025-05-20");
    for (cursor, expected) in [
        (None, Some("2025-04-30")),
        (Some("2025-01-31"), Some("2025-04-30")),
        (Some("2025-04-30"), None),
        (Some("2025-05-31"), None),
    ] {
        let mut schedule = FeeSchedule::new(
            "acc".to_string(),
            "asset".to_string(),
            1_000_000,
            FeeFrequency::Monthly,
            day("2025-01-01"),
            None,
        )
        .expect("schedule");
        schedule.last_applied_period = cursor.map(day);
        assert_eq!(
            schedule.cursor_resuming_on(today),
            expected.map(day),
            "{cursor:?}"
        );
    }
}

// FEE-032 — a rate is accepted strictly below 100 % a year: 100 % itself is refused,
// like anything above, on creation and on edit.
#[test]
fn fee_032_a_rate_of_a_hundred_percent_is_refused_like_anything_above() {
    let schedule = |rate| {
        FeeSchedule::new(
            "acc".to_string(),
            "asset".to_string(),
            rate,
            FeeFrequency::Annually,
            day("2024-01-01"),
            None,
        )
    };
    let existing = || schedule(1_000_000).expect("schedule");
    assert!(schedule(99_999_999).is_ok());
    assert!(existing().update_from(99_999_999, None, true).is_ok());
    for refused in [100_000_000, 100_000_001, 150_000_000] {
        assert!(matches!(
            schedule(refused),
            Err(FeeScheduleError::RateAboveHundred)
        ));
        assert!(matches!(
            existing().update_from(refused, None, true),
            Err(FeeScheduleError::RateAboveHundred)
        ));
    }
}
