//! What can be recorded in an account: one recording, and several tried in order.

/// One recording, and its application to an account.
mod op;
/// Recordings tried in order on an account in memory.
mod simulation;

pub use op::{RecordingOp, TradeOp};
pub use simulation::{RecordingJudgment, RecordingStep};
