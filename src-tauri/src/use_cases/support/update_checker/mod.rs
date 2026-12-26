//! Update checker — detects, downloads, and installs application updates.
//!
//! Exposes the Tauri commands (`check_for_update`, `download_update`, `install_update`,
//! `get_startup_failure`, `install_last_version`, `open_download_page`, `get_failed_update`,
//! `forget_failed_update`) and the shared [`UpdateState`] that must be managed
//! via `app_handle.manage()` at startup.

#[cfg(feature = "app")]
pub mod api;
pub mod error;
mod kept_installers;
pub mod service;
mod version_install;

#[cfg(feature = "app")]
pub use api::*;
pub use error::{UpdateError, VersionInstallError};
pub use service::{StartupFailure, UpdateChannel, UpdateInfo, UpdateState};
