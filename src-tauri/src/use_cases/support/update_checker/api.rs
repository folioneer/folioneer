//! Tauri command handlers for application update management.
// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;
use tauri::{AppHandle, Manager};

use super::error::{UpdateError, VersionInstallError};
use super::kept_installers::KeptInstallers;
use super::service::{self, StartupFailure, UpdateInfo, UpdateState};
use super::version_install::{self, VersionInstalls};
use crate::core::{FailedUpdate, WayBack, BACKEND};

/// Manages what the commands read, before the portfolio opens: all of it is needed when it
/// does not (UPD-018). Returns where the failure of the start is kept for the window (UPD-018A).
pub fn manage_state(app_handle: &AppHandle, data_dir: &std::path::Path) -> Arc<StartupFailure> {
    app_handle.manage(Arc::new(UpdateState::new()));
    // UPD-043, UPD-047 — what a way back left, read by the updater and the window.
    app_handle.manage(WayBack::in_folder(data_dir));
    // UPD-044, UPD-045 — the installers kept, and the installations of this launch.
    app_handle.manage(KeptInstallers::in_folder(data_dir));
    app_handle.manage(VersionInstalls::default());
    let startup_failure = Arc::new(StartupFailure::default());
    app_handle.manage(Arc::clone(&startup_failure));
    startup_failure
}

/// Checks whether a new application version is available (UPD-001, UPD-025).
///
/// Returns `None` if the application is up to date; `AccessRefused` when the update
/// server refuses this build's access (UPD-028), `OperationFailed` for any other failure
/// (UPD-036) — staying silent at startup is the window's (UPD-021). Emits
/// `"update:available"` on the app handle if an update is found.
#[tauri::command]
#[specta::specta]
pub async fn check_for_update(app_handle: AppHandle) -> Result<Option<UpdateInfo>, UpdateError> {
    service::check(&app_handle).await
}

/// Starts downloading the available update in the background (UPD-006).
///
/// Returns immediately — the download runs as a detached async task.
/// Progress is reported via `"update:progress"` events (UPD-008).
/// On success, emits `"update:complete"` (UPD-011).
/// On failure, emits `"update:error"` (UPD-023).
/// Concurrent download requests are silently ignored (UPD-010).
#[tauri::command]
#[specta::specta]
pub async fn download_update(
    app_handle: AppHandle,
    update_state: tauri::State<'_, Arc<UpdateState>>,
) -> Result<(), UpdateError> {
    let state = Arc::clone(&update_state);
    // service::download already logs and emits update:error on failure
    tauri::async_runtime::spawn(async move {
        let _ = service::download(app_handle, state).await;
    });
    Ok(())
}

/// Installs the downloaded update and restarts the application (UPD-013).
///
/// Must be called after `download_update` has completed successfully.
/// Returns an error if no downloaded update is available.
#[tauri::command]
#[specta::specta]
pub async fn install_update(
    app_handle: AppHandle,
    update_state: tauri::State<'_, Arc<UpdateState>>,
) -> Result<(), UpdateError> {
    service::install(app_handle, Arc::clone(&update_state)).await
}

/// UPD-018A — the failure that stopped the portfolio from opening at startup, if any:
/// the window asks for it once it is ready, as the event was sent before it listened.
#[tauri::command]
#[specta::specta]
pub fn get_startup_failure(
    startup_failure: tauri::State<'_, Arc<StartupFailure>>,
) -> Option<crate::core::StartFailure> {
    startup_failure.read()
}

/// UPD-042, UPD-045, UPD-046 — installs the version that last opened the portfolio this start was
/// refused for, then restarts the application: only a refusal is answered. The `automatic`
/// return is tried once a launch. `"version:progress"` (percent 0–100) tells a download.
#[tauri::command]
#[specta::specta]
pub async fn install_last_version(
    app_handle: AppHandle,
    startup_failure: tauri::State<'_, Arc<StartupFailure>>,
    installs: tauri::State<'_, VersionInstalls>,
    automatic: bool,
) -> Result<(), VersionInstallError> {
    let failure = startup_failure.read();
    Err(version_install::install_last_version(&app_handle, &installs, failure, automatic).await)
}

/// UPD-046 — opens the page every version is downloaded from, in French or else in English.
#[tauri::command]
#[specta::specta]
pub async fn open_download_page(in_french: bool) -> Result<(), UpdateError> {
    version_install::open_download_page(in_french).await
}

/// UPD-047 — the update that failed, until it is told.
#[tauri::command]
#[specta::specta]
pub fn get_failed_update(way_back: tauri::State<'_, WayBack>) -> Option<FailedUpdate> {
    way_back.failed_update()
}

/// UPD-047 — it was told.
#[tauri::command]
#[specta::specta]
pub fn forget_failed_update(way_back: tauri::State<'_, WayBack>) {
    if let Err(error) = way_back.keep_failed_update(None) {
        tracing::warn!(target: BACKEND, err = %format!("{error:#}"), "Failed update not forgotten (UPD-047)");
    }
}
