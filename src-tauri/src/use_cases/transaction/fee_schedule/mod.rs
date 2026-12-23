//! Fee schedule use case: the recurring fee schedule of a holding, created, changed, deleted
//! and read once the account allows it (FEE-030, FEE-060, FEE-062, FEE-077, ACC-061).

/// Tauri command handlers.
#[cfg(feature = "app")]
mod api;
/// What the use case answers when it refuses.
mod error;
/// The account checked, then the schedule written.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::FeeScheduleCommandError;
pub use orchestrator::FeeScheduleUseCase;
