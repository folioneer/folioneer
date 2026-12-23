//! What an annual fee rate takes each period, and whether it is unusually low for an annual
//! rate (FEE-035, FEE-036).

use super::fee_schedule::{check_annual_rate, FeeFrequency};
use crate::context::fee_schedule::error::FeeScheduleError;
use serde::{Deserialize, Serialize};
use specta::Type;

/// FEE-036 — an annual rate below this, 0.1 % in micro-percent, is unusually low.
const UNUSUALLY_LOW_BELOW_PERCENT_MICROS: i64 = 100_000;

/// What an annual rate takes each period at a frequency (FEE-035), with the flag of a rate
/// unusually low (FEE-036). Informative: what a period removes stays the generation's
/// (FEE-041).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, Type)]
pub struct PeriodFeeRate {
    /// The annual rate ÷ the periods of a year, in micro-percent, floored (FEE-035).
    pub rate_percent_micros: i64,
    /// Whether the annual rate is unusually low, whatever the frequency (FEE-036).
    pub unusually_low: bool,
    /// The annual rate the given rate would make if it were taken each period, in
    /// micro-percent: given with the flag, except for a yearly schedule, where it would be
    /// the rate itself (FEE-036).
    pub annual_rate_if_period_percent_micros: Option<i64>,
}

impl PeriodFeeRate {
    /// Reads an annual rate at a frequency. A rate a schedule refuses is refused the same
    /// way (FEE-035): `RateNotPositive`, `RateAboveHundred`.
    pub fn of(
        annual_rate_percent_micros: i64,
        frequency: FeeFrequency,
    ) -> Result<Self, FeeScheduleError> {
        check_annual_rate(annual_rate_percent_micros)?;
        let periods = frequency.periods_per_year();
        let unusually_low = annual_rate_percent_micros < UNUSUALLY_LOW_BELOW_PERCENT_MICROS;
        Ok(Self {
            rate_percent_micros: annual_rate_percent_micros / periods,
            unusually_low,
            annual_rate_if_period_percent_micros: (unusually_low && periods > 1)
                .then_some(annual_rate_percent_micros * periods),
        })
    }
}

#[cfg(test)]
#[path = "period_fee_rate_tests.rs"]
mod tests;
