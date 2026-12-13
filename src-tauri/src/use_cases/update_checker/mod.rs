//! Update checker — detects, downloads, and installs application updates.
//!
//! Exposes the Tauri commands (`check_for_update`, `download_update`, `install_update`,
//! `get_startup_failure`) and the shared [`UpdateState`] that must be managed
//! via `app_handle.manage()` at startup.

#[cfg(feature = "app")]
pub mod api;
pub mod error;
pub mod service;

#[cfg(feature = "app")]
pub use api::*;
pub use error::UpdateError;
pub use service::{StartupFailure, UpdateChannel, UpdateInfo, UpdateState};
