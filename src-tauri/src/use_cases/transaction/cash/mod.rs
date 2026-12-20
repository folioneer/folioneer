//! Cash use case: the deposit and the withdrawal (CSH-022, CSH-032), from the window, by name
//! for the agent and the command line, and previewed (AGT-072).

/// Tauri command handlers (`record_deposit`, `record_withdrawal`).
#[cfg(feature = "app")]
mod api;
/// A deposit or a withdrawal named by what a person typed (CLI-027, AGT-044).
mod named;
/// The cash moved in and out, from the window.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use named::{Cash, CashAmount};
pub use orchestrator::CashUseCase;
