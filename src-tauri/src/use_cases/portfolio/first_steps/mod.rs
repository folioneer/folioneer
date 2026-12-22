//! First steps (FST): which of a new portfolio's steps are done, read from the user's
//! portfolio as it stands — an account, holdings brought in, prices — for the window's entry.

/// Tauri command handler (`get_first_steps`).
#[cfg(feature = "app")]
pub mod api;
/// Orchestrator reading each step from the accounts, the assets' prices and the provider choice.
pub mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use orchestrator::{BackupsKept, FirstSteps, FirstStepsUseCase};
