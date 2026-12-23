use crate::context::account::AccountError;
use crate::context::fee_schedule::FeeScheduleError;

/// Use-case composite for the fee schedule's commands: what the account refuses, then what the
/// schedule does.
#[derive(Debug, thiserror::Error, serde::Serialize, specta::Type)]
#[serde(untagged)]
pub enum FeeScheduleCommandError {
    /// The account's rejection: unknown, archived, its management fees disabled, a date.
    #[error(transparent)]
    Account(#[from] AccountError),
    /// The schedule's rejection: its rate, its dates, one that exists or that is missing.
    #[error(transparent)]
    FeeSchedule(#[from] FeeScheduleError),
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
