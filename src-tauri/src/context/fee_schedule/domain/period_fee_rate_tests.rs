use super::*;
use crate::context::fee_schedule::domain::FeeSchedule;
use crate::shared::domain::iso_date::day;

fn reading(annual_rate_percent_micros: i64, frequency: FeeFrequency) -> PeriodFeeRate {
    PeriodFeeRate::of(annual_rate_percent_micros, frequency).expect("a rate a schedule accepts")
}

// FEE-S1 — a monthly rate typed as an annual one: the rate each month, the flag, and the
// annual rate it would make.
#[test]
fn fee_s1_a_monthly_rate_typed_as_an_annual_one_is_flagged_with_the_annual_rate_it_makes() {
    let rate = reading(62_500, FeeFrequency::Monthly);

    assert_eq!(rate.rate_percent_micros, 5_208);
    assert!(rate.unusually_low);
    assert_eq!(rate.annual_rate_if_period_percent_micros, Some(750_000));
}

// FEE-S2 — a usual rate: the rate each quarter, and no flag.
#[test]
fn fee_s2_a_usual_rate_is_read_per_quarter_and_not_flagged() {
    let rate = reading(800_000, FeeFrequency::Quarterly);

    assert_eq!(rate.rate_percent_micros, 200_000);
    assert!(!rate.unusually_low);
    assert_eq!(rate.annual_rate_if_period_percent_micros, None);
}

// FEE-035 — the rate of a period is floored at a micro-percent, never rounded up.
#[test]
fn fee_035_the_rate_of_a_period_is_floored() {
    assert_eq!(
        reading(1_000_000, FeeFrequency::Monthly).rate_percent_micros,
        83_333
    );
    assert_eq!(
        reading(999_999, FeeFrequency::Quarterly).rate_percent_micros,
        249_999
    );
    assert_eq!(
        reading(750_000, FeeFrequency::Annually).rate_percent_micros,
        750_000
    );
}

// FEE-036 — below 0.1 % is unusually low, 0.1 % itself is not.
#[test]
fn fee_036_the_flag_starts_below_a_tenth_of_a_percent() {
    assert!(reading(99_999, FeeFrequency::Monthly).unusually_low);
    assert!(!reading(100_000, FeeFrequency::Monthly).unusually_low);
}

// FEE-036 — a quarterly schedule's low rate comes with four times itself.
#[test]
fn fee_036_a_low_quarterly_rate_comes_with_the_annual_rate_it_makes() {
    let rate = reading(50_000, FeeFrequency::Quarterly);

    assert_eq!(rate.annual_rate_if_period_percent_micros, Some(200_000));
}

// FEE-036 — a yearly schedule's low rate is flagged, with no annual rate beside it.
#[test]
fn fee_036_a_low_yearly_rate_is_flagged_alone() {
    let rate = reading(50_000, FeeFrequency::Annually);

    assert!(rate.unusually_low);
    assert_eq!(rate.annual_rate_if_period_percent_micros, None);
}

// FEE-035 — a rate a schedule refuses gives no figure and no flag.
#[test]
fn fee_035_a_rate_a_schedule_refuses_is_refused() {
    for frequency in [
        FeeFrequency::Monthly,
        FeeFrequency::Quarterly,
        FeeFrequency::Annually,
    ] {
        assert!(matches!(
            PeriodFeeRate::of(0, frequency),
            Err(FeeScheduleError::RateNotPositive)
        ));
        assert!(matches!(
            PeriodFeeRate::of(-1, frequency),
            Err(FeeScheduleError::RateNotPositive)
        ));
        assert!(matches!(
            PeriodFeeRate::of(100_000_000, frequency),
            Err(FeeScheduleError::RateAboveHundred)
        ));
    }
}

// FEE-035 — the bounds are the schedule's own: what one refuses, the other refuses.
#[test]
fn fee_035_a_rate_is_read_exactly_when_a_schedule_accepts_it() {
    for rate in [-1, 0, 1, 99_999_999, 100_000_000] {
        let schedule = FeeSchedule::new(
            "acc".into(),
            "asset".into(),
            rate,
            FeeFrequency::Monthly,
            day("2026-01-01"),
            None,
        );
        assert_eq!(
            PeriodFeeRate::of(rate, FeeFrequency::Monthly).is_ok(),
            schedule.is_ok(),
            "rate {rate}"
        );
    }
}
