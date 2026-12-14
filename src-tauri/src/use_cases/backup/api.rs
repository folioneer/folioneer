// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::path::PathBuf;
use std::sync::Arc;

use crate::core::logger::BACKEND;
use crate::core::{RestoredAtStart, WayBack};
use tauri::{AppHandle, State};

use super::at_start::{OfferedCopy, RestoreAtStartUseCase};
use super::error::BackupError;
use super::orchestrator::{
    BackupReport, BackupSummary, BackupUseCase, KeptCopy, RestoreComparison, RestoreReport,
    RestoreSource,
};

/// BAK-010 to BAK-013 — saves the whole portfolio to one file in `folder`.
#[tauri::command]
#[specta::specta]
pub async fn save_backup(
    uc: State<'_, Arc<BackupUseCase>>,
    folder: String,
) -> Result<BackupReport, BackupError> {
    uc.save(&PathBuf::from(folder)).await
}

/// BAK-030 — the copies of the portfolio kept on this computer.
#[tauri::command]
#[specta::specta]
pub async fn get_kept_copies(
    uc: State<'_, Arc<BackupUseCase>>,
) -> Result<Vec<KeptCopy>, BackupError> {
    uc.kept_copies()
}

/// BAK-020, BAK-027 — what the portfolio in place and `source` hold, before a restore.
#[tauri::command]
#[specta::specta]
pub async fn compare_restore(
    uc: State<'_, Arc<BackupUseCase>>,
    source: RestoreSource,
) -> Result<RestoreComparison, BackupError> {
    uc.compare(&source).await
}

/// BAK-021 to BAK-027 — replaces the portfolio in place with `source`, once put aside.
#[tauri::command]
#[specta::specta]
pub async fn restore_portfolio(
    uc: State<'_, Arc<BackupUseCase>>,
    source: RestoreSource,
) -> Result<RestoreReport, BackupError> {
    uc.restore(&source).await
}

/// UPD-041 — the copy offered in place of a portfolio too recent, if this version can read one.
/// Known, as the two commands after it, only while the start is refused for that (UPD-040).
#[tauri::command]
#[specta::specta]
pub async fn get_offered_copy(
    uc: State<'_, Arc<RestoreAtStartUseCase>>,
) -> Result<Option<OfferedCopy>, BackupError> {
    uc.offered_copy().await
}

/// BAK-029 — what `source` holds, before it takes the place of a portfolio too recent.
#[tauri::command]
#[specta::specta]
pub async fn read_restore_at_start(
    uc: State<'_, Arc<RestoreAtStartUseCase>>,
    source: RestoreSource,
) -> Result<BackupSummary, BackupError> {
    uc.holds(&source).await
}

/// BAK-029 — replaces a portfolio too recent with `source`, once put aside, then restarts the
/// application: it answers only when it is refused.
#[tauri::command]
#[specta::specta]
pub async fn restore_at_start(
    app_handle: AppHandle,
    uc: State<'_, Arc<RestoreAtStartUseCase>>,
    source: RestoreSource,
) -> Result<(), BackupError> {
    uc.restore(&source).await?;
    app_handle.restart()
}

/// UPD-047 — the restore of a refused start, until it is told.
#[tauri::command]
#[specta::specta]
pub fn get_restored_at_start(way_back: State<'_, WayBack>) -> Option<RestoredAtStart> {
    way_back.restored()
}

/// UPD-047 — that restore was told: it is forgotten.
#[tauri::command]
#[specta::specta]
pub fn forget_restored_at_start(way_back: State<'_, WayBack>) {
    if let Err(e) = way_back.keep_restored(None) {
        tracing::warn!(target: BACKEND, err = ?e, "a restore told is not forgotten (UPD-047)");
    }
}
