// Allow unreachable lint as tauri::command and specta::specta macros generate false positives
#![allow(clippy::unreachable)]

use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Manager, State, WebviewWindow};

use super::error::DataExportError;
use super::orchestrator::{DataExportUseCase, ExportFormat, ExportReport};
use crate::shared::infrastructure::picked_path::PickedPaths;

/// EXP-010, BAK-012 — the system's picker opened for the folder an export or a backup is written
/// into: its path, or none when the user closes it. Only a folder picked here is written into.
#[tauri::command]
#[specta::specta]
pub async fn pick_export_folder(window: WebviewWindow) -> Option<String> {
    window.state::<PickedPaths>().pick_folder(&window).await
}

/// EXP-010 to EXP-016 — writes every account, asset, transaction and price into `folder`, the
/// last one picked, as CSV or JSON, and says where and how much.
#[tauri::command]
#[specta::specta]
pub async fn export_portfolio(
    uc: State<'_, Arc<DataExportUseCase>>,
    picked: State<'_, PickedPaths>,
    format: ExportFormat,
    folder: String,
) -> Result<ExportReport, DataExportError> {
    uc.export(format, &picked_folder(&picked, &folder)?).await
}

/// EXP-010 — `folder` once it is known to be the last one picked.
fn picked_folder(picked: &PickedPaths, folder: &str) -> Result<PathBuf, DataExportError> {
    picked
        .folder
        .picked(folder)
        .ok_or(DataExportError::FolderUnavailable)
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
