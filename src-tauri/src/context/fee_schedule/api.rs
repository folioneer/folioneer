use super::{FeeFrequency, FeeScheduleError, PeriodFeeRate};

/// Reads what an annual rate takes each period at a frequency, and whether it is unusually
/// low for an annual rate (FEE-035, FEE-036). Writes nothing and reads no portfolio.
#[tauri::command]
#[specta::specta]
pub fn get_period_fee_rate(
    annual_rate_percent_micros: i64,
    frequency: FeeFrequency,
) -> Result<PeriodFeeRate, FeeScheduleError> {
    PeriodFeeRate::of(annual_rate_percent_micros, frequency)
}
