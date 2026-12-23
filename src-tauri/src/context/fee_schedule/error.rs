/// The fee schedule context's errors; each serializes as `{ "code": "VariantName" }`.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type, Clone, PartialEq, Eq)]
#[serde(tag = "code")]
pub enum FeeScheduleError {
    /// The annual rate is zero or negative (FEE-032).
    #[error("Annual rate must be strictly positive")]
    RateNotPositive,
    /// The annual rate is at or above 100% (FEE-032).
    #[error("Annual rate must be below 100%")]
    RateAboveHundred,
    /// The schedule end_date is not strictly after start_date (FEE-032).
    #[error("End date must be after start date")]
    EndBeforeStart,
    /// A fee schedule for this (account, asset) pair already exists (FEE-031).
    #[error("A fee schedule for this account and asset already exists")]
    ScheduleAlreadyExists,
    /// No fee schedule found for the given (account, asset) pair (FEE-060).
    #[error("Fee schedule not found")]
    ScheduleNotFound,
    /// A repository failure; the cause is logged, never sent.
    #[error("An unexpected database error occurred")]
    DatabaseError,
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
