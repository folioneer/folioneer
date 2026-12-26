//! Write-off use case: a quantity that leaves a holding without proceeds (WOF).

/// Tauri command handlers for the write-off.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// The free functions the agent calls (AGT-065, AGT-072).
mod headless_api;
/// Cross-BC orchestrator.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{WriteOffError, WriteOffTask};
pub use headless_api::{preview_named_write_off, record_named_write_off, WriteOff};
pub use orchestrator::WriteOffUseCase;
