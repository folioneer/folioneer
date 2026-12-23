//! PFL-032, PFL-040 — a profile chosen or removed; another one in use ends the AI agents'
//! sessions (AGT-100D).

/// Tauri command handlers.
#[cfg(feature = "app")]
mod api;
/// The orchestrator: the profiles first, then the AI agents.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::ProfileInUseUseCase;
