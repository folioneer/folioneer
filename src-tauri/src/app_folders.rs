//! The folders the window keeps its data and its logs in, made at startup.

use std::fs;
use std::path::PathBuf;

use anyhow::Context;
use tauri::Manager;

use crate::shared::infrastructure::{app_directories, e2e_run};

/// Application directory paths resolved at startup.
#[derive(Debug, Clone)]
pub(crate) struct AppDirectories {
    /// Path to the app-scoped local data directory (database location).
    pub(crate) local_data_dir: PathBuf,
    /// Path to the app-scoped log directory (log file location).
    pub(crate) log_dir: PathBuf,
}

/// The folders of this run, created when missing.
pub(crate) fn create_app_dirs(app: &tauri::AppHandle) -> anyhow::Result<AppDirectories> {
    // A debug build keeps its data and logs in development folders of its own; an E2E
    // run injects an isolated data folder so each run starts from a clean database.
    // Only a release build opens the installed application's folders.
    let (local_data_dir, log_dir) = if cfg!(debug_assertions) {
        app_directories::development_directories(e2e_run::e2e_data_dir())
            .with_context(|| "Failed to get the development directories")?
    } else {
        let path_resolver = app.path();
        let local_data_dir = path_resolver
            .app_local_data_dir()
            .with_context(|| "Failed to get app local data directory")?;
        let log_dir = path_resolver
            .app_log_dir()
            .with_context(|| "Failed to get app log directory")?;
        (local_data_dir, log_dir)
    };
    fs::create_dir_all(&local_data_dir).with_context(|| "Failed to create data directory")?;
    fs::create_dir_all(&log_dir).with_context(|| "Failed to create log directory")?;

    Ok(AppDirectories {
        local_data_dir,
        log_dir,
    })
}
