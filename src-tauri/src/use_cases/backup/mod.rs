//! Backup (BAK): the whole portfolio saved to one file, and the portfolio in place replaced by
//! a backup or by a copy this computer keeps, after being put aside.

/// Tauri command handlers.
#[cfg(feature = "app")]
pub mod api;
/// Flat wire-facing error enum (`BackupError`).
pub mod error;
/// Orchestrator of a save, a comparison and a restore.
pub mod orchestrator;

#[cfg(feature = "app")]
pub use api::*;
pub use error::BackupError;
pub use orchestrator::{
    AgentsConnected, AgentsKeptOut, BackupReport, BackupSummary, BackupUseCase, KeptCopy,
    KeptCopyOrigin, RestoreComparison, RestoreReport, RestoreSource,
};
