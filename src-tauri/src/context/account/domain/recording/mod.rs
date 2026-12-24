//! What can be recorded in an account: one recording, and several tried in order.

/// Which steps of a day the account refuses.
mod day_trials;
/// One recording, and its application to an account.
mod op;
/// Recordings tried in order on an account in memory.
mod simulation;

pub(crate) use day_trials::DayTrials;
pub use op::{RecordingOp, TradeOp};
pub use simulation::{RecordingJudgment, RecordingStep};
