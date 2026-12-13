//! Tauri command handlers for application update management.
// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::sync::Arc;
use tauri::AppHandle;

use super::error::UpdateError;
use super::service::{self, StartupFailure, UpdateInfo, UpdateState};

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

/// UPD-018A / UPD-035 — the failure that stopped the portfolio from opening at startup, if any:
/// the window asks for it once it is ready, as the event was sent before it listened.
#[tauri::command]
#[specta::specta]
pub fn get_startup_failure(
    startup_failure: tauri::State<'_, Arc<StartupFailure>>,
) -> Option<crate::core::MigrationFailure> {
    startup_failure.read()
}
