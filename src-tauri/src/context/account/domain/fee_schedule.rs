use crate::context::account::error::AccountError;
use crate::shared::domain::iso_date::iso_text;
use crate::shared::infrastructure::uow::UnitOfWork;
use anyhow::Result;
use async_trait::async_trait;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

/// Recurrence frequency for a management fee schedule (FEE-030).
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Type)]
pub enum FeeFrequency {
    /// Deduction applied monthly (12 periods per year).
    Monthly,
    /// Deduction applied quarterly (4 periods per year).
    Quarterly,
    /// Deduction applied annually (1 period per year).
    Annually,
}

impl FeeFrequency {
    /// Number of deduction periods per calendar year (FEE-034).
    pub fn periods_per_year(self) -> i64 {
        match self {
            FeeFrequency::Monthly => 12,
            FeeFrequency::Quarterly => 4,
            FeeFrequency::Annually => 1,
        }
    }

    /// The boundary of the period that contains `date`: the last day of its month, its
    /// quarter or its year (FEE-042). `None` only at the ceiling of representable dates.
    pub fn period_end_containing(self, date: Date) -> Option<Date> {
        let month = match self {
            FeeFrequency::Monthly => date.month(),
            FeeFrequency::Quarterly => ((date.month() - 1) / 3) * 3 + 3, // 3, 6, 9, or 12
            FeeFrequency::Annually => 12,
        };
        Some(Date::new(date.year(), month, 1).ok()?.last_of_month())
    }

    /// The boundary of the period immediately following the one ending at `boundary`.
    pub fn next_period_end(self, boundary: Date) -> Option<Date> {
        self.period_end_containing(boundary.tomorrow().ok()?)
    }

    /// The boundary of the last period completed on `today` (FEE-040): today's own when
    /// today ends a period, otherwise the one before.
    pub fn last_completed_period_end(self, today: Date) -> Option<Date> {
        let current = self.period_end_containing(today)?;
        if current <= today {
            return Some(current);
        }
        let first_month = match self {
            FeeFrequency::Monthly => today.month(),
            FeeFrequency::Quarterly => ((today.month() - 1) / 3) * 3 + 1,
            FeeFrequency::Annually => 1,
        };
        Date::new(today.year(), first_month, 1)
            .ok()?
            .yesterday()
            .ok()
    }
}

/// FEE-048 — the deterministic identity of a generated deduction: derived from the holding
/// it charges (account, asset) and its period boundary, never from the schedule's own id, so
/// a period generated twice is one transaction.
/// One-off deductions (FEE-02x) keep a freshly generated uuid v4 — this function is never
/// called for them.
pub fn generated_deduction_id(account_id: &str, asset_id: &str, period_boundary: Date) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!(
        "{account_id}|{asset_id}|{}",
        iso_text(period_boundary)
    ));
    let hex: String = digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("fee-{hex}")
}

impl std::fmt::Display for FeeFrequency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FeeFrequency::Monthly => "Monthly",
            FeeFrequency::Quarterly => "Quarterly",
            FeeFrequency::Annually => "Annually",
        })
    }
}

impl std::str::FromStr for FeeFrequency {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "Monthly" => Ok(FeeFrequency::Monthly),
            "Quarterly" => Ok(FeeFrequency::Quarterly),
            "Annually" => Ok(FeeFrequency::Annually),
            _ => Err(()),
        }
    }
}

/// A recurring management fee schedule for an (account, asset) pair (FEE-030).
///
/// `annual_rate_percent_micros` is in micro-percent: 1% = 1_000_000,
/// 100% = 100_000_000. Must be strictly positive and strictly below 100_000_000.
#[derive(Debug, Serialize, Deserialize, Clone, Type)]
pub struct FeeSchedule {
    /// Unique identifier.
    pub id: String,
    /// The account this schedule applies to.
    pub account_id: String,
    /// The asset being charged the management fee.
    pub asset_id: String,
    /// Annual management fee rate in micro-percent (1% = 1_000_000, FEE-032).
    pub annual_rate_percent_micros: i64,
    /// How often the deduction is applied within a year.
    pub frequency: FeeFrequency,
    /// ISO date when the schedule becomes effective (YYYY-MM-DD).
    #[specta(type = String)]
    pub start_date: Date,
    /// Optional ISO date when the schedule ends (YYYY-MM-DD). None = open-ended.
    #[specta(type = Option<String>)]
    pub end_date: Option<Date>,
    /// Whether the schedule is currently active (FEE-061).
    pub active: bool,
    /// The last completed period boundary that was applied, as ISO date (FEE-043).
    /// None when no periods have been applied yet. A derived read of the schedule's
    /// `FeeCatchUpPosition`; never written through the schedule itself.
    #[specta(type = Option<String>)]
    pub last_applied_period: Option<Date>,
}

/// FEE-032 — an annual rate, in micro-percent, is strictly positive (`RateNotPositive`) and
/// strictly below 100 % (`RateAboveHundred`).
pub(super) fn check_annual_rate(annual_rate_percent_micros: i64) -> Result<(), AccountError> {
    if annual_rate_percent_micros <= 0 {
        return Err(AccountError::RateNotPositive);
    }
    if annual_rate_percent_micros >= 100_000_000 {
        return Err(AccountError::RateAboveHundred);
    }
    Ok(())
}

impl FeeSchedule {
    /// Creates a new FeeSchedule with a generated ID.
    ///
    /// FEE-032 — validates: rate > 0 (`RateNotPositive`),
    /// rate < 100_000_000 (`RateAboveHundred`: 100 % itself is refused), end_date > start_date (`EndBeforeStart`).
    pub fn new(
        account_id: String,
        asset_id: String,
        annual_rate_percent_micros: i64,
        frequency: FeeFrequency,
        start_date: Date,
        end_date: Option<Date>,
    ) -> Result<Self, AccountError> {
        check_annual_rate(annual_rate_percent_micros)?;
        if let Some(end) = end_date {
            if end <= start_date {
                return Err(AccountError::EndBeforeStart);
            }
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            account_id,
            asset_id,
            annual_rate_percent_micros,
            frequency,
            start_date,
            end_date,
            active: true,
            last_applied_period: None,
        })
    }

    /// Applies an edit to the editable fields (FEE-060/061) and returns the updated
    /// aggregate to persist. `frequency` and `start_date` are immutable after creation.
    ///
    /// FEE-032 — validates: rate > 0 (`RateNotPositive`),
    /// rate < 100_000_000 (`RateAboveHundred`: 100 % itself is refused), end_date > start_date (`EndBeforeStart`).
    pub fn update_from(
        mut self,
        annual_rate_percent_micros: i64,
        end_date: Option<Date>,
        active: bool,
    ) -> Result<Self, AccountError> {
        check_annual_rate(annual_rate_percent_micros)?;
        if let Some(end) = end_date {
            if end <= self.start_date {
                return Err(AccountError::EndBeforeStart);
            }
        }
        self.annual_rate_percent_micros = annual_rate_percent_micros;
        self.end_date = end_date;
        self.active = active;
        Ok(self)
    }

    /// FEE-061 — where the cursor of a schedule switched back on `today` moves: the pause is
    /// not charged, so it passes every period completed while paused. `None` when it stands
    /// there already.
    pub fn cursor_resuming_on(&self, today: Date) -> Option<Date> {
        self.frequency
            .last_completed_period_end(today)
            .filter(|boundary| {
                self.last_applied_period
                    .is_none_or(|cursor| cursor < *boundary)
            })
    }

    /// Reconstructs a FeeSchedule from storage without validation.
    #[allow(clippy::too_many_arguments)]
    pub fn restore(
        id: String,
        account_id: String,
        asset_id: String,
        annual_rate_percent_micros: i64,
        frequency: FeeFrequency,
        start_date: Date,
        end_date: Option<Date>,
        active: bool,
        last_applied_period: Option<Date>,
    ) -> Self {
        Self {
            id,
            account_id,
            asset_id,
            annual_rate_percent_micros,
            frequency,
            start_date,
            end_date,
            active,
            last_applied_period,
        }
    }
}

/// Interface for fee schedule persistence.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait FeeScheduleRepository: Send + Sync {
    /// Fetches the fee schedule for a given (account, asset) pair.
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeSchedule>>;
    /// Fetches all active fee schedules.
    async fn get_all_active(&self) -> Result<Vec<FeeSchedule>>;
    /// Fetches the active fee schedules of one account.
    async fn get_active_by_account(&self, account_id: &str) -> Result<Vec<FeeSchedule>>;
    /// Fetches every fee schedule of one account, active or not.
    async fn get_by_account(&self, account_id: &str) -> Result<Vec<FeeSchedule>>;
    /// Inserts a new fee schedule.
    async fn insert(&self, schedule: &FeeSchedule) -> Result<()>;
    /// Updates an existing fee schedule in place.
    async fn update(&self, schedule: &FeeSchedule) -> Result<()>;
    /// Deletes a fee schedule by (account_id, asset_id). No-op if not found (FEE-062).
    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()>;
    /// Deletes every one of the account's fee schedules inside `unit` (ADR-006).
    async fn delete_all_of_account_in(&self, unit: &mut UnitOfWork, account_id: &str)
        -> Result<()>;
}

/// The fee catch-up cursor (FEE-043) as a record of its own, identified by the schedule's
/// `(account_id, asset_id)` — not a field of `FeeSchedule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FeeCatchUpPosition {
    /// The account of the schedule this position belongs to.
    pub account_id: String,
    /// The charged asset of the schedule this position belongs to.
    pub asset_id: String,
    /// The boundary date (ISO `YYYY-MM-DD`) of the most recently generated or skipped
    /// period (FEE-043).
    #[specta(type = String)]
    pub last_applied_period: Date,
}

/// Interface for fee catch-up position persistence (FEE-043).
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait FeeCatchUpRepository: Send + Sync {
    /// Fetches the catch-up position for a given (account, asset) pair, if generation has
    /// ever run for that holding.
    async fn get_by_account_asset(
        &self,
        account_id: &str,
        asset_id: &str,
    ) -> Result<Option<FeeCatchUpPosition>>;
    /// Fetches every catch-up position of one account.
    async fn get_by_account(&self, account_id: &str) -> Result<Vec<FeeCatchUpPosition>>;
    /// Moves the stored position to `incoming` (FEE-043): `last_applied_period` becomes the
    /// later of the two, never moving backwards.
    async fn upsert(&self, incoming: FeeCatchUpPosition) -> Result<FeeCatchUpPosition>;
    /// Deletes the catch-up position of one (account, asset) pair. No-op if absent.
    async fn delete_by_account_asset(&self, account_id: &str, asset_id: &str) -> Result<()>;
    /// Deletes every one of the account's catch-up positions inside `unit` (ADR-006).
    async fn delete_all_of_account_in(&self, unit: &mut UnitOfWork, account_id: &str)
        -> Result<()>;
}

#[cfg(test)]
mod rate_bound_tests {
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
                Err(AccountError::RateAboveHundred)
            ));
            assert!(matches!(
                existing().update_from(refused, None, true),
                Err(AccountError::RateAboveHundred)
            ));
        }
    }
}
