//! Cash use case: the deposit and the withdrawal (CSH-022, CSH-032), from the window, by name
//! for the agent and the command line, and previewed (AGT-072).

/// Tauri command handlers (`record_deposit`, `record_withdrawal`).
#[cfg(feature = "app")]
mod api;
/// The free functions the agent and the command line call (CLI-027, AGT-044).
mod headless_api;
/// The cash moved in and out, from the window.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use headless_api::{preview_cash, record_cash, Cash, CashAmount};
pub use orchestrator::CashUseCase;
