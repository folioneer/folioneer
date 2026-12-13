// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

use super::error::BackupError;
use super::orchestrator::{
    BackupReport, BackupUseCase, KeptCopy, RestoreComparison, RestoreReport, RestoreSource,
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
