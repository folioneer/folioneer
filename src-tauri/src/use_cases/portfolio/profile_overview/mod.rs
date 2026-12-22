//! PFL-055 — every profile with its own figures, never added across profiles.

/// Tauri command handler for the overview.
#[cfg(feature = "app")]
mod api;
/// What the overview fails with (`ProfileOverviewError`).
mod error;
/// The orchestrator: each profile's total value and performance, computed within it.
mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::ProfileOverviewError;
pub use orchestrator::{ProfileOverview, ProfileOverviewRow, ProfileOverviewUseCase};
