//! Fee schedule (FEE): the recurring rule that says which share of a holding a fund takes, how
//! often and from when, and the cursor of the periods already charged. The deduction itself is
//! the account's.

/// The command that reads a rate, with no portfolio.
#[cfg(feature = "app")]
mod api;
/// The fee schedule service.
mod application;
/// The schedule, its periods, its cursor, and their repository traits.
mod domain;
/// The context's error enum (`FeeScheduleError`).
mod error;
/// The storage of the schedules and of their cursors.
mod infrastructure;

#[cfg(feature = "app")]
pub use api::*;
pub use application::FeeScheduleService;
pub use domain::*;
pub use error::FeeScheduleError;
pub use infrastructure::{SqliteFeeCatchUpRepository, SqliteFeeScheduleRepository};
