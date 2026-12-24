//! Write-off use case: a quantity that leaves a holding without proceeds (WOF).

/// Tauri command handlers for the write-off.
#[cfg(feature = "app")]
mod api;
/// Use-case-owned typed errors (composite + application leaf).
mod error;
/// Cross-BC orchestrator.
mod orchestrator;
/// The free functions the agent calls (AGT-065, AGT-072).
mod text_api;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{WriteOffError, WriteOffTask};
pub use orchestrator::WriteOffUseCase;
pub use text_api::{preview_named_write_off, record_named_write_off, WriteOff};
